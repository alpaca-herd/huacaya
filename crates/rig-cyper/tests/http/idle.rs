//! A subsequent checkout or dropping the client can also close a socket.
//! Wait for server-side EOF before allowing either event.
use super::tcp::*;
use compio::time::timeout;
use futures::channel::oneshot;
use rig_cyper::CyperClient;
#[cfg(feature = "rig-047")]
use rig_http::http_client::{Bytes, HttpClientExt, Request};
#[cfg(not(feature = "rig-047"))]
use rig_http_048::http_client::{Bytes, HttpClientExt, Request};
use std::{
    io::{ErrorKind, Read},
    time::{Duration, Instant},
};

const IDLE: Duration = Duration::from_millis(250);
const WINDOW: Duration = Duration::from_secs(5);

fn expect_eof(mut socket: impl Read) {
    // read_exact retries Interrupted during long waits. A byte of another
    // request, a timeout or a reset must still fail the test.
    let err = socket.read_exact(&mut [0]).expect_err("unexpected reuse");
    assert_eq!(err.kind(), ErrorKind::UnexpectedEof, "{err}");
}

async fn fetch(http: &CyperClient, url: &str) -> Bytes {
    let req = Request::get(url);
    #[cfg(feature = "rig-047")]
    let body = http
        .send(req.body(Bytes::new()).unwrap())
        .await
        .unwrap()
        .into_body()
        .await;
    #[cfg(not(feature = "rig-047"))]
    let body = http
        .send(req.body(Bytes::new().into()).unwrap())
        .await
        .unwrap()
        .into_body()
        .read_all()
        .await;
    body.unwrap()
}

async fn check_expiry(http: CyperClient, idle: Duration, window: Duration) {
    let (closed, observed) = oneshot::channel();
    let (url, peer) = server(move |listener| {
        let mut socket = accept(&listener);
        request(&mut socket);
        reply(&mut socket, "200 OK", "", b"original");
        request(&mut socket);
        let start = Instant::now();
        reply(&mut socket, "200 OK", "", b"reused");
        socket.set_read_timeout(Some(window)).unwrap();
        expect_eof(&mut socket);
        closed.send(start.elapsed()).unwrap();

        let mut next = accept(&listener);
        request(&mut next);
        reply(&mut next, "200 OK", "Connection: close\r\n", b"fresh");
    });

    assert_eq!(fetch(&http, &url).await, "original");
    assert_eq!(fetch(&http, &url).await, "reused");
    let elapsed = timeout(window, observed)
        .await
        .expect("idle socket did not close without another checkout")
        .unwrap();
    assert!(elapsed >= idle, "connection closed early after {elapsed:?}");
    println!(
        "idle_pool driver={:?} closed_before_checkout=true first_socket_ms={}",
        compio::runtime::Runtime::current().driver_type(),
        elapsed.as_millis()
    );
    assert_eq!(fetch(&http, &url).await, "fresh");
    peer.join().unwrap();
}

#[compio::test]
async fn idle_pool_closes_without_checkout() {
    let http = CyperClient::builder()
        .configure(|b| b.no_proxy())
        .pool_idle_timeout(IDLE)
        .io_timeout(WINDOW)
        .build()
        .unwrap();
    check_expiry(http, IDLE, WINDOW).await;
}

#[compio::test]
#[ignore = "allows two scans of the default 90 second idle timeout"]
async fn idle_pool_expiry() {
    check_expiry(
        super::client(),
        Duration::from_secs(90),
        Duration::from_secs(210),
    )
    .await;
}

#[compio::test]
async fn zero_idle_limit_closes_each_connection_even_without_expiry() {
    let (closed, observed) = oneshot::channel();
    let (url, peer) = server(move |listener| {
        for body in [b"one", b"two"] {
            let mut socket = accept(&listener);
            request(&mut socket);
            reply(&mut socket, "200 OK", "", body);
            expect_eof(&mut socket);
        }
        closed.send(()).unwrap();
    });
    let http = CyperClient::builder()
        .configure(|b| b.no_proxy())
        .pool_idle_timeout(None)
        .pool_max_idle_per_host(0)
        .build()
        .unwrap();
    timeout(WINDOW, async {
        assert_eq!(fetch(&http, &url).await, "one");
        assert_eq!(fetch(&http, &url).await, "two");
        observed.await.unwrap();
    })
    .await
    .unwrap();
    peer.join().unwrap();
}

#[compio::test]
async fn disabling_expiry_keeps_the_pool_across_clones() {
    let (url, peer) = server(|listener| {
        let mut socket = accept(&listener);
        for body in [b"one", b"two"] {
            request(&mut socket);
            reply(&mut socket, "200 OK", "", body);
        }
    });
    let http = CyperClient::builder()
        .configure(|b| b.no_proxy().pool_idle_timeout(IDLE))
        .pool_idle_timeout(None)
        .build()
        .unwrap();
    timeout(WINDOW, async {
        let other = http.clone();
        assert_eq!(fetch(&http, &url).await, "one");
        drop(http);
        compio::time::sleep(IDLE * 3).await;
        assert_eq!(fetch(&other, &url).await, "two");
    })
    .await
    .unwrap();
    peer.join().unwrap();
}

#[compio::test]
async fn http2_eviction_preserves_an_active_response() {
    use compio::net::TcpListener;
    use futures::future::join;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let http = CyperClient::builder()
        .configure(|b| b.no_proxy().http2_prior_knowledge())
        .pool_idle_timeout(IDLE)
        .build()
        .unwrap();
    let peer = async {
        let (socket, _) = listener.accept().await.unwrap();
        let mut conn = h2::server::handshake(socket.into_poll_fd().unwrap())
            .await
            .unwrap();
        for slow in [false, true] {
            let (_, mut send) = conn.accept().await.unwrap().unwrap();
            let mut body = send.send_response(http::Response::new(()), false).unwrap();
            if slow {
                // Drive the connection past two pool scans with an open response.
                body.send_data(Bytes::from_static(b"still "), false)
                    .unwrap();
                assert!(timeout(IDLE * 3, conn.accept()).await.is_err());
            }
            body.send_data(Bytes::from_static(b"open"), true).unwrap();
        }
        // The client remains alive while the server observes shutdown.
        assert!(conn.accept().await.is_none());
    };
    let requests = async {
        assert_eq!(fetch(&http, &url).await, "open");
        assert_eq!(fetch(&http, &url).await, "still open");
    };
    timeout(WINDOW, join(peer, requests)).await.unwrap();
}
