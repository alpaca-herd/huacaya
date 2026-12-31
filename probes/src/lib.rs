//! Checks the unmodified Cyper types independently of the adapter.
#![forbid(unsafe_code)]
#![cfg_attr(
    not(feature = "sync"),
    doc = r#"
The ordinary request future captures Cyper's local shared client.

```compile_fail,E0277
fn require_send_static<T: Send + 'static>(_: T) {}
fn check(request: cyper::RequestBuilder) {
    require_send_static(request.send());
}
```

The executor future fails Send even if the client is owned.

```compile_fail,E0277
fn require_send_static<T: Send + 'static>(_: T) {}
fn check(client: cyper::Client, request: cyper::Request) {
    require_send_static(async move { client.execute(request).await });
}
```
"#
)]

use futures_util::StreamExt;
use rig_http::http_client::{BoxedStream, Error, LazyBody};
use static_assertions::assert_impl_all;

#[cfg(not(feature = "sync"))]
static_assertions::assert_not_impl_any!(cyper::Client: Send, Sync);
#[cfg(feature = "sync")]
assert_impl_all!(cyper::Client: Send, Sync);

assert_impl_all!(cyper::Response: Send);
assert_impl_all!(cyper::Error: Send, Sync);

// Type-check actual erased Rig outputs without constructing a network response.
pub fn lazy(response: cyper::Response) -> LazyBody {
    Box::pin(async move { response.bytes().await.map_err(Error::transient) })
}

pub fn stream(response: cyper::Response) -> BoxedStream {
    Box::pin(
        response
            .bytes_stream()
            .map(|chunk| chunk.map_err(Error::transient)),
    )
}

#[cfg(feature = "sync")]
pub fn requests(client: cyper::Client, request: cyper::Request, builder: cyper::RequestBuilder) {
    fn require_send_static<T: Send + 'static>(_: T) {}
    require_send_static(builder.send());
    require_send_static(async move { client.execute(request).await });
}

#[cfg(all(test, feature = "sync"))]
#[test]
fn foreign_thread_request_hits_thread_guard() {
    let client = cyper::Client::builder().no_proxy().build().unwrap();
    // Keep the final handle on its owner. Poll the clone from a *different*
    // Compio thread so a missing runtime cannot explain the failure.
    let future = client.get("http://127.0.0.1:1/").unwrap().send();
    let worker = std::thread::spawn(move || {
        let rt = compio::runtime::Runtime::new().unwrap();
        rt.block_on(future)
    });
    let panic = worker.join().expect_err("expected Cyper's thread guard");
    let text = panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or_default();
    assert!(
        text.contains("SendWrapper") && text.contains("thread"),
        "{text}"
    );
    drop(client);
}

// Check the release candidate's actual body constructor too.
pub fn unified(response: cyper::Response) -> rig_http_048::http_client::ResponseBody {
    use rig_http_048::http_client::{Error, ResponseBody};
    ResponseBody::stream(
        response
            .bytes_stream()
            .map(|chunk| chunk.map_err(Error::transient)),
    )
}

#[cfg(test)]
#[test]
fn live_body_can_be_read_and_dropped_on_another_runtime() {
    use compio::runtime::Runtime;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::mpsc,
        thread,
        time::Duration,
    };
    let deadline = Duration::from_secs(4);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (send_body, gate) = mpsc::channel();
    let (closed, dropped) = futures_channel::oneshot::channel();
    let peer = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket.set_read_timeout(Some(deadline)).unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            socket.read_exact(&mut byte).unwrap();
            head.push(byte[0]);
        }
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n")
            .unwrap();
        gate.recv_timeout(deadline).unwrap();
        socket.write_all(b"body").unwrap();
        assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        closed.send(()).unwrap();
    });
    Runtime::new().unwrap().block_on(async {
        compio::time::timeout(deadline, async {
            let client = cyper::Client::builder().no_proxy().build().unwrap();
            let response = client.get(url).unwrap().send().await.unwrap();
            let mut body = response.bytes_stream();
            let reader = thread::spawn(move || {
                Runtime::new().unwrap().block_on(async move {
                    send_body.send(()).unwrap();
                    let mut bytes = Vec::new();
                    while bytes.len() < 4 {
                        bytes.extend_from_slice(&body.next().await.unwrap().unwrap());
                    }
                    assert_eq!(bytes, b"body");
                    drop(body);
                });
            });
            dropped.await.unwrap();
            reader.join().unwrap();
        })
        .await
        .unwrap();
    });
    peer.join().unwrap();
}
