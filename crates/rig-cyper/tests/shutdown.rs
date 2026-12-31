//! The last Compio runtime handle can disappear while another caller is parked.
use compio::runtime::Runtime;
use futures::{FutureExt, executor::block_on, poll};
use rig_cyper::CyperClient;
#[cfg(feature = "rig-047")]
use rig_http::http_client::{Bytes, Error, HttpClientExt, Request};
#[cfg(not(feature = "rig-047"))]
use rig_http_048::http_client::{Bytes, Error, HttpClientExt, Request, RequestBody};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    num::NonZeroUsize,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Wake, Waker},
    thread,
    time::Duration,
};

#[cfg(feature = "rig-047")]
fn get(uri: &str) -> Request<Bytes> {
    Request::get(uri).body(Bytes::new()).unwrap()
}

#[cfg(not(feature = "rig-047"))]
fn get(uri: &str) -> Request<RequestBody> {
    Request::get(uri).body(Bytes::new().into()).unwrap()
}

#[derive(Default)]
struct Notified(AtomicBool);

impl Wake for Notified {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[test]
fn queued_request_wakes_up_on_shutdown() {
    let owner = Runtime::new().unwrap();
    let client = owner.block_on(async {
        CyperClient::builder()
            .queue_capacity(NonZeroUsize::MIN)
            .build()
            .unwrap()
    });
    let signal = Arc::new(Notified::default());
    let waker = Waker::from(signal.clone());
    let mut cx = Context::from_waker(&waker);
    // Park the runtime so one request queues and the other waits for room.
    let payload = Arc::new(());
    let mut req = get("http://127.0.0.1:1/");
    req.extensions_mut().insert(payload.clone());
    let mut queued = Box::pin(client.send(req));
    let mut waiting = Box::pin(client.send(get("http://127.0.0.1:1/")));
    assert!(queued.as_mut().poll(&mut cx).is_pending());
    block_on(async { assert!(poll!(&mut waiting).is_pending()) });
    signal.0.store(false, Ordering::SeqCst);
    drop(owner);
    assert!(matches!(
        waiting.now_or_never(),
        Some(Err(Error::Permanent(_)))
    ));
    assert!(
        matches!(queued.now_or_never(), Some(Err(Error::Permanent(_)))),
        "a queued request was left waiting after owner shutdown"
    );
    assert!(
        signal.0.load(Ordering::SeqCst),
        "the reply waiter was not woken"
    );
    assert_eq!(
        Arc::strong_count(&payload),
        1,
        "a dead queue retained the request"
    );
    drop(client);
}

#[test]
fn timed_read_queued_just_before_shutdown_is_released() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut buf = BufReader::new(&mut socket);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert!(buf.read_line(&mut head).unwrap() > 0);
        }
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n")
            .unwrap();
        socket
    });
    let owner = Runtime::new().unwrap();
    let response = owner.block_on(async {
        let client = CyperClient::builder()
            .configure(|b| b.no_proxy())
            .io_timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        client.send(get(&format!("http://{addr}/"))).await.unwrap()
    });
    let _socket = server.join().unwrap();
    #[cfg(feature = "rig-047")]
    let mut body = response.into_body();
    #[cfg(not(feature = "rig-047"))]
    let mut body = Box::pin(response.into_body().read_all());
    block_on(async { assert!(poll!(&mut body).is_pending()) });
    drop(owner);
    assert!(
        matches!(body.now_or_never(), Some(Err(Error::Permanent(_)))),
        "a queued body read was left waiting after owner shutdown"
    );
}
