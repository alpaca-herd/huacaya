//! Long-running observation of the locked Cyper/Hyper connection pool.
use super::{client, tcp::*};
use compio::time::{sleep, timeout};
use futures::channel::oneshot;
use rig_http::http_client::{Bytes, HttpClientExt, Request};
use std::{
    io::Read,
    time::{Duration, Instant},
};

#[compio::test]
#[ignore = "waits beyond hyper-util's 90 second default pool idle timeout"]
async fn idle_pool_expiry() {
    let (closed, mut observed) = oneshot::channel();
    let (url, server) = server(move |listener| {
        let mut socket = accept(&listener);
        for _ in 0..2 {
            request(&mut socket);
            reply(&mut socket, "200 OK", "", b"original");
        }
        let start = Instant::now();
        socket
            .set_read_timeout(Some(Duration::from_secs(110)))
            .unwrap();
        assert_eq!(
            socket.read(&mut [0]).unwrap(),
            0,
            "expired socket was reused"
        );
        closed.send(start.elapsed()).unwrap();
        let mut next = accept(&listener);
        request(&mut next);
        reply(&mut next, "200 OK", "Connection: close\r\n", b"fresh");
    });
    let http = client();
    let fetch = || async {
        http.send(Request::get(&url).body(Bytes::new()).unwrap())
            .await
            .unwrap()
            .into_body()
            .await
            .unwrap()
    };
    assert_eq!(fetch().await, "original");
    assert_eq!(fetch().await, "original");
    sleep(Duration::from_secs(94)).await;
    let before = observed.try_recv().unwrap();
    assert_eq!(fetch().await, "fresh");
    let elapsed = match before {
        Some(t) => t,
        None => timeout(Duration::from_secs(3), observed)
            .await
            .unwrap()
            .unwrap(),
    };
    println!(
        "idle_pool driver={:?} closed_before_checkout={} first_socket_ms={}",
        compio::runtime::Runtime::current().driver_type(),
        before.is_some(),
        elapsed.as_millis()
    );
    server.join().unwrap();
}
