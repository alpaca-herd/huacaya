//! Saturate a single Compio pool from four independent caller threads.
//! Use a separate test process so socket counts exclude unrelated test peers.
use std::{io::ErrorKind, net::SocketAddr, num::NonZeroUsize, thread, time::Duration};

use compio::{
    io::{AsyncRead, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{sleep, timeout},
};
use futures::{StreamExt, channel::oneshot, executor::block_on, future::join_all, stream};
use rig_cyper::CyperClient;

#[cfg(feature = "rig-047")]
use rig_http::http_client::{Bytes, HttpClientExt, Request};
#[cfg(not(feature = "rig-047"))]
use rig_http_048::http_client::{Bytes, HttpClientExt, Request, reject_non_success};

const CALLERS: usize = 4;
const BATCH: usize = 64;

async fn serve(mut socket: TcpStream) {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let (n, bytes) = socket.read(Vec::with_capacity(1024)).await.unwrap();
        assert!(n > 0 && head.len() < 8192);
        head.extend_from_slice(&bytes);
    }
    let head = std::str::from_utf8(&head).unwrap();
    let id = head
        .strip_prefix("GET /")
        .unwrap()
        .split_once(' ')
        .unwrap()
        .0
        .parse::<usize>()
        .unwrap();
    let kind = id % 4;
    let status = if kind == 3 {
        "503 Unavailable"
    } else {
        "200 OK"
    };
    let message = format!("id={id}");
    let len = message.len() + if matches!(kind, 1 | 2) { 128 } else { 0 };
    socket.write_all(format!("HTTP/1.1 {status}\r\nX-Case: {id}\r\nConnection: close\r\nContent-Length: {len}\r\n\r\n{message}"))
        .await.unwrap();
    if kind == 1 {
        // Wait for the client to abandon the unfinished response.
        match socket.read(Vec::with_capacity(1)).await.0 {
            Ok(0) => {}
            Err(e) if e.kind() == ErrorKind::ConnectionReset => {}
            other => panic!("no peer cancellation for #{id}: {other:?}"),
        }
    }
    // kind 2 closes early without waiting for the client.
}

async fn issue(client: &CyperClient, addr: SocketAddr, id: usize) {
    let req = Request::get(format!("http://{addr}/{id}"));
    #[cfg(feature = "rig-047")]
    let reply = client.send_streaming(req.body(Bytes::new()).unwrap()).await;
    #[cfg(not(feature = "rig-047"))]
    let reply = reject_non_success(
        client
            .send(req.body(Bytes::new().into()).unwrap())
            .await
            .unwrap(),
    )
    .await;

    let expected = format!("id={id}");
    if id % 4 == 3 {
        let err = reply.err().unwrap();
        assert_eq!(err.non_success_status().unwrap(), 503);
        assert_eq!(err.non_success_body(), Some(expected.as_str()));
        assert_eq!(err.non_success_headers().unwrap()["x-case"], id.to_string());
        return;
    }
    let response = reply.unwrap();
    assert_eq!(response.headers()["x-case"], id.to_string());
    let mut body = response.into_body();
    let mut received = Vec::new();
    while received.len() < expected.len() {
        received.extend_from_slice(&body.next().await.unwrap().unwrap());
    }
    assert_eq!(received, expected.as_bytes());
    match id % 4 {
        0 => assert!(body.next().await.is_none()),
        1 => drop(body),
        2 => {
            assert!(body.next().await.unwrap().unwrap_err().is_transient());
            assert!(body.next().await.is_none());
        }
        _ => unreachable!(),
    }
}

async fn run(timed: bool, rounds: usize) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut builder = CyperClient::builder()
        .configure(|b| b.no_proxy())
        .max_in_flight(NonZeroUsize::new(8).unwrap())
        .queue_capacity(NonZeroUsize::new(4).unwrap());
    if timed {
        builder = builder.io_timeout(Duration::from_secs(5));
    }
    let http = builder.build().unwrap();
    let mut workers = Vec::new();
    let mut finished = Vec::new();
    for caller in 0..CALLERS {
        let client = http.clone();
        let (done, rx) = oneshot::channel();
        finished.push(rx);
        workers.push(thread::spawn(move || {
            let offset = caller * BATCH * rounds;
            block_on(
                stream::iter(offset..offset + BATCH * rounds)
                    .for_each_concurrent(16, |id| issue(&client, addr, id)),
            );
            done.send(()).unwrap();
        }));
    }
    let count = CALLERS * BATCH * rounds;
    let peer = listener
        .incoming()
        .take(count)
        .for_each_concurrent(32, |socket| serve(socket.unwrap()));
    let (_, results) = futures::join!(peer, join_all(finished));
    for worker in workers {
        worker.join().unwrap();
    }
    for result in results {
        result.unwrap();
    }
    println!(
        "mixed driver={:?} timed={timed} requests={count} cancelled={} truncated={} rejected={} complete={}",
        compio::runtime::Runtime::current().driver_type(),
        count / 4,
        count / 4,
        count / 4,
        count / 4
    );
}

#[cfg(target_os = "linux")]
fn socket_count() -> usize {
    std::fs::read_dir("/proc/self/fd")
        .unwrap()
        .flatten()
        .filter_map(|e| e.path().read_link().ok())
        .filter(|link| link.as_os_str().as_encoded_bytes().starts_with(b"socket:["))
        .count()
}

#[compio::test]
async fn concurrent_replies_and_cancellations_stay_isolated() {
    let rounds =
        std::env::var("RIG_CYPER_STRESS_ROUNDS").map_or(1, |v| v.parse::<usize>().unwrap());
    assert!((1..=128).contains(&rounds));
    #[cfg(target_os = "linux")]
    let initial = socket_count();
    for timed in [false, true] {
        timeout(Duration::from_secs(60), run(timed, rounds))
            .await
            .unwrap();
        #[cfg(target_os = "linux")]
        {
            timeout(Duration::from_secs(3), async {
                while socket_count() > initial {
                    sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("sockets remained open after the run");
            println!("sockets initial={initial} final={}", socket_count());
        }
    }
}
