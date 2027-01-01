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
    io::Read,
    time::{Duration, Instant},
};

const IDLE: Duration = Duration::from_millis(250);
const WINDOW: Duration = Duration::from_secs(5);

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
        assert_eq!(socket.read(&mut [0]).unwrap(), 0, "expected EOF");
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
        .configure(|b| b.no_proxy().pool_idle_timeout(IDLE))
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
