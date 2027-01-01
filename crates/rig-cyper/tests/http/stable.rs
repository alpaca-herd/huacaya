use std::{
    io::{ErrorKind, Read, Write},
    net::TcpStream,
    num::NonZeroUsize,
    thread,
    time::{Duration, SystemTime},
};

use super::{client, tcp::*};
use compio::{
    runtime::Runtime,
    time::{sleep, timeout},
};
use futures::{StreamExt, channel::oneshot, poll};
use rig::providers::openai::OpenAIConfig;
use rig_cyper::CyperClient;
use rig_http::http_client::{
    Bytes, DynHttpClient, Error, HttpClientExt, LazyBody, MultipartForm, Request, Response,
    StreamingResponse, multipart::Part,
};

fn get(url: &str) -> Request<Bytes> {
    Request::get(url).body(Bytes::new()).unwrap()
}

fn closed(socket: &mut TcpStream) {
    match socket.read(&mut [0]) {
        Ok(0) => {}
        Err(e) if matches!(e.kind(), ErrorKind::ConnectionReset | ErrorKind::BrokenPipe) => {}
        other => panic!("client did not close the cancelled connection: {other:?}"),
    }
}

#[compio::test]
async fn rig_contracts() {
    fn handle<T: HttpClientExt + Clone + Send + Sync + 'static>() {}
    fn unary(_: impl Future<Output = Result<Response<LazyBody>, Error>> + Send + 'static) {}
    fn streaming(_: impl Future<Output = Result<StreamingResponse, Error>> + Send) {}
    fn body<T: Send + 'static>() {}
    handle::<CyperClient>();
    body::<LazyBody>();
    body::<StreamingResponse>();
    let http = client();
    unary(http.send(get("/")));
    unary(http.send_multipart(Request::new(MultipartForm::new())));
    streaming(http.send_streaming(get("/")));
    let _ = DynHttpClient::new(http);
}

#[compio::test]
async fn response_head_is_lazy_and_clones_reuse_the_connection() {
    let (release, gate) = std::sync::mpsc::channel();
    let (url, worker) = server(move |listener| {
        let mut socket = accept(&listener);
        let (head, bytes) = request(&mut socket);
        assert!(head.starts_with("PATCH /v1/items?a=one%20two&b=2 HTTP/1.1\r\n"));
        assert!(
            head.to_lowercase()
                .contains("authorization: bearer dummy\r\n")
        );
        assert_eq!(head.to_lowercase().matches("x-tag: ").count(), 2);
        assert_eq!(bytes, b"abc\x00\xff");
        socket
            .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 5\r\nX-Tag: a\r\nX-Tag: b\r\n\r\n")
            .unwrap();
        gate.recv_timeout(Duration::from_secs(4)).unwrap();
        socket.write_all(b"first").unwrap();
        assert!(request(&mut socket).0.starts_with("GET /next "));
        reply(&mut socket, "204 No Content", "", b"");
    });
    let http = client();
    let req = Request::patch(format!("{url}/v1/items?a=one%20two&b=2"))
        .header("Authorization", "Bearer dummy")
        .header("X-Tag", "a")
        .header("X-Tag", "b")
        .body(Bytes::from_static(b"abc\x00\xff"))
        .unwrap();
    let res = http.send(req).await.unwrap();
    assert_eq!(res.status(), 201);
    assert_eq!(res.version(), http::Version::HTTP_11);
    assert_eq!(
        res.headers().get_all("x-tag").iter().collect::<Vec<_>>(),
        ["a", "b"]
    );
    release.send(()).unwrap();
    assert_eq!(res.into_body().await.unwrap(), "first");
    let future = http.clone().send(get(&format!("{url}/next")));
    drop(http);
    let res = future.await.unwrap();
    assert_eq!(res.status(), 204);
    assert!(res.into_body().await.unwrap().is_empty());
    worker.join().unwrap();
}

#[compio::test]
async fn multipart_preserves_names_files_and_binary_payload() {
    let form = MultipartForm::new()
        .boundary("rig-hello")
        .text("model", "测试")
        .file(
            "file",
            "a\"\n.wav",
            "audio/wav".parse().unwrap(),
            Bytes::from_static(b"\x00\xffwave"),
        )
        .part(Part::bytes("file", "two"));
    let (url, worker) = server(|listener| {
        let mut socket = accept(&listener);
        let (head, body) = request(&mut socket);
        let head = head.to_lowercase();
        assert!(head.starts_with("post /upload "));
        assert_eq!(head.matches("content-type:").count(), 1);
        assert!(head.contains("multipart/form-data; boundary=\"rig-hello\""));
        assert!(head.contains("x-custom: present"));
        assert!(!head.contains("transfer-encoding:"));
        let mut expected =
            "--rig-hello\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n测试\r\n"
                .as_bytes()
                .to_vec();
        expected.extend_from_slice(b"--rig-hello\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a%22%0A.wav\"\r\nContent-Type: audio/wav\r\n\r\n\x00\xffwave\r\n");
        expected.extend_from_slice(b"--rig-hello\r\nContent-Disposition: form-data; name=\"file\"\r\n\r\ntwo\r\n--rig-hello--\r\n");
        assert_eq!(body, expected);
        reply(&mut socket, "200 OK", "", b"uploaded");
    });
    let req = Request::post(format!("{url}/upload"))
        .header("Content-Type", "application/json")
        .header("Content-Length", "1")
        .header("Transfer-Encoding", "chunked")
        .header("X-Custom", "present")
        .body(form)
        .unwrap();
    let res = client().send_multipart(req).await.unwrap();
    assert_eq!(res.into_body().await.unwrap(), "uploaded");
    worker.join().unwrap();
}

#[compio::test]
async fn malformed_input_is_permanent_and_redirects_are_not_followed() {
    let http = client();
    for url in ["/relative", "ftp://127.0.0.1/test", "http://a:b@127.0.0.1/"] {
        assert!(matches!(
            http.send(get(url)).await,
            Err(Error::Permanent(_))
        ));
    }
    let unsupported = Request::get("https://rig.local.test")
        .version(http::Version::HTTP_3)
        .body(Bytes::new())
        .unwrap();
    assert!(matches!(
        http.send(unsupported).await,
        Err(Error::Permanent(_))
    ));
    for boundary in ["", "bad\r\nboundary", "end ", "bad\"boundary"] {
        let req = Request::post("http://127.0.0.1/")
            .body(MultipartForm::new().boundary(boundary))
            .unwrap();
        assert!(matches!(
            http.send_multipart(req).await,
            Err(Error::Permanent(_))
        ));
    }
    let (url, worker) = server(|listener| {
        let mut socket = accept(&listener);
        request(&mut socket);
        reply(
            &mut socket,
            "307 Temporary Redirect",
            "Location: /elsewhere\r\n",
            b"moved",
        );
    });
    let err = http.send(get(&url)).await.err().unwrap();
    assert_eq!(err.non_success_status().unwrap(), 307);
    assert_eq!(err.non_success_body(), Some("moved"));
    assert!(!err.is_transient());
    worker.join().unwrap();
}

#[compio::test]
async fn non_success_headers_body_and_retry_policy_survive_all_paths() {
    let (url, worker) = server(|listener| {
        for _ in 0..4 {
            let mut socket = accept(&listener);
            request(&mut socket);
            reply(
                &mut socket,
                "429 Too Many Requests",
                "Connection: close\r\nRetry-After: 9\r\nX-Request-ID: req-42\r\nContent-Type: application/json\r\n",
                br#"{"error":{"message":"slow down","code":"quota"}}"#,
            );
        }
    });
    let http = client();
    let errors = [
        http.send(get(&url)).await.err().unwrap(),
        http.send_streaming(get(&url)).await.err().unwrap(),
        http.send_multipart(
            Request::post(&url)
                .body(MultipartForm::new().text("a", "b"))
                .unwrap(),
        )
        .await
        .err()
        .unwrap(),
    ];
    for err in errors {
        assert!(err.is_transient());
        assert_eq!(err.non_success_status().unwrap(), 429);
        assert_eq!(err.non_success_headers().unwrap()["retry-after"], "9");
        assert!(err.non_success_body().unwrap().contains("slow down"));
    }
    let provider = OpenAIConfig::new("local").with_base_url(url).connect(http);
    let err = provider.chat("test").call("hello").await.err().unwrap();
    let report = err.report();
    assert_eq!(report.http_status, Some(429));
    assert_eq!(
        report.retry_after(SystemTime::now()),
        Some(Duration::from_secs(9))
    );
    assert!(report.retryable);
    assert_eq!(report.request_id.as_deref(), Some("req-42"));
    worker.join().unwrap();
}

#[compio::test]
async fn diagnostics_are_bounded_and_keep_partial_bytes() {
    const LIMIT: usize = 65536;
    let (url, worker) = server(|listener| {
        for len in [LIMIT, LIMIT + 1] {
            let mut socket = accept(&listener);
            request(&mut socket);
            reply(
                &mut socket,
                "503 Unavailable",
                "Connection: close\r\n",
                &vec![b'x'; len],
            );
        }
        let mut socket = accept(&listener);
        request(&mut socket);
        socket.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 13\r\nContent-Type: text/plain; charset=windows-1252\r\n\r\ncaf\xe9").unwrap();
    });
    let http = client();
    for len in [LIMIT, LIMIT + 1] {
        let err = http.send(get(&url)).await.err().unwrap();
        assert!(err.is_transient());
        let mut expected = "x".repeat(LIMIT);
        if len > LIMIT {
            expected.push_str("\n[Response body truncated after 64 KiB]");
        }
        assert_eq!(err.non_success_body(), Some(expected.as_str()));
    }
    let err = http.send_streaming(get(&url)).await.err().unwrap();
    assert_eq!(err.non_success_body(), Some("café"));
    assert!(!err.is_transient());
    worker.join().unwrap();
}

#[compio::test]
async fn broken_body_is_reported_once_for_stream_and_lazy() {
    let (url, worker) = server(|listener| {
        for _ in 0..2 {
            let mut socket = accept(&listener);
            request(&mut socket);
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 123\r\n\r\nshort")
                .unwrap();
        }
    });
    let http = client();
    let mut body = http.send_streaming(get(&url)).await.unwrap().into_body();
    assert_eq!(body.next().await.unwrap().unwrap(), "short");
    assert!(body.next().await.unwrap().unwrap_err().is_transient());
    assert!(body.next().await.is_none());
    let body = http.send(get(&url)).await.unwrap().into_body();
    assert!(body.await.unwrap_err().is_transient());
    worker.join().unwrap();
}

#[compio::test]
async fn cancelling_before_headers_skips_queued_jobs_and_frees_capacity() {
    let (seen, sent) = oneshot::channel();
    let (url, worker) = server(move |listener| {
        let mut first = accept(&listener);
        assert!(request(&mut first).0.starts_with("GET /slow "));
        seen.send(()).unwrap();
        closed(&mut first);
        let mut next = accept(&listener);
        assert!(request(&mut next).0.starts_with("GET /new "));
        reply(&mut next, "200 OK", "", b"new article");
    });
    let http = CyperClient::builder()
        .configure(|b| b.no_proxy())
        .max_in_flight(NonZeroUsize::MIN)
        .queue_capacity(NonZeroUsize::MIN)
        .build()
        .unwrap();
    timeout(Duration::from_secs(4), async {
        let mut first = Box::pin(http.send(get(&format!("{url}/slow"))));
        assert!(poll!(&mut first).is_pending());
        sent.await.unwrap();
        // One request in the queue, one waiting outside. Neither should reach the server.
        for path in ["queued", "waiting"] {
            let mut pending = Box::pin(http.send(get(&format!("{url}/{path}"))));
            assert!(poll!(&mut pending).is_pending());
        }
        drop(first);
        let next = http.send(get(&format!("{url}/new"))).await.unwrap();
        assert_eq!(next.into_body().await.unwrap(), "new article");
    })
    .await
    .unwrap();
    worker.join().unwrap();
}

#[compio::test]
async fn cancellation_releases_unread_and_pending_bodies() {
    for timed in [false, true] {
        let mut builder = CyperClient::builder()
            .configure(|b| b.no_proxy())
            .max_in_flight(NonZeroUsize::MIN);
        if timed {
            builder = builder.io_timeout(Duration::from_secs(8));
        }
        cancel_bodies(builder.build().unwrap()).await;
    }
}

async fn cancel_bodies(http: CyperClient) {
    let (url, worker) = server(|listener| {
        for stage in 0..3 {
            let mut socket = accept(&listener);
            request(&mut socket);
            // The first caller cancels as soon as it sees headers. A later
            // write to that connection can race a successful cancellation.
            let mut response = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
            if stage != 0 {
                response.extend_from_slice(b"3\r\nold\r\n");
            }
            socket.write_all(&response).unwrap();
            closed(&mut socket);
        }
        let mut socket = accept(&listener);
        request(&mut socket);
        reply(&mut socket, "200 OK", "", b"fresh");
    });
    timeout(Duration::from_secs(4), async {
        drop(http.send(get(&url)).await.unwrap());
        let mut lazy = http.send(get(&url)).await.unwrap().into_body();
        assert!(timeout(Duration::from_millis(30), &mut lazy).await.is_err());
        drop(lazy);
        let mut stream = http.send_streaming(get(&url)).await.unwrap().into_body();
        assert_eq!(stream.next().await.unwrap().unwrap(), "old");
        assert!(
            timeout(Duration::from_millis(30), stream.next())
                .await
                .is_err()
        );
        // Drop a live, blocked stream on a different thread.
        thread::spawn(move || drop(stream)).join().unwrap();
        let next = http.send(get(&url)).await.unwrap();
        assert_eq!(next.into_body().await.unwrap(), "fresh");
    })
    .await
    .unwrap();
    worker.join().unwrap();
}

#[compio::test]
async fn slow_consumer_does_not_block_an_independent_exchange() {
    let (url, worker) = server(|listener| {
        let mut first = accept(&listener);
        request(&mut first);
        first
            .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
            .unwrap();
        chunk(&mut first, b"start");
        let mut second = accept(&listener);
        request(&mut second);
        reply(&mut second, "200 OK", "", b"parallel");
        chunk(&mut first, b"middle");
        chunk(&mut first, b"end");
        chunk(&mut first, b"");
    });
    let http = client();
    let mut stream = http.send_streaming(get(&url)).await.unwrap().into_body();
    assert_eq!(stream.next().await.unwrap().unwrap(), "start");
    let res = http.send(get(&url)).await.unwrap();
    assert_eq!(res.into_body().await.unwrap(), "parallel");
    sleep(Duration::from_millis(25)).await;
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        bytes.extend_from_slice(&chunk.unwrap());
    }
    assert_eq!(bytes, b"middleend");
    worker.join().unwrap();
}

#[compio::test]
async fn timeout_applies_to_io_and_excludes_unpolled_time() {
    let (closed_tx, closed_rx) = oneshot::channel();
    let (url, worker) = server(move |listener| {
        let mut first = accept(&listener);
        request(&mut first);
        closed(&mut first);
        let mut second = accept(&listener);
        request(&mut second);
        second
            .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
            .unwrap();
        chunk(&mut second, b"ready");
        closed(&mut second);
        closed_tx.send(()).unwrap();
    });
    let http = CyperClient::builder()
        .configure(|b| b.no_proxy())
        .io_timeout(Duration::from_millis(150))
        .build()
        .unwrap();
    let err = http.send(get(&url)).await.err().unwrap();
    assert!(err.is_transient());
    assert!(err.to_string().contains("timed out"));
    let mut stream = http.send_streaming(get(&url)).await.unwrap().into_body();
    sleep(Duration::from_millis(250)).await;
    assert_eq!(stream.next().await.unwrap().unwrap(), "ready");
    assert!(stream.next().await.unwrap().unwrap_err().is_transient());
    assert!(stream.next().await.is_none());
    timeout(Duration::from_secs(3), closed_rx)
        .await
        .unwrap()
        .unwrap();
    worker.join().unwrap();
}

#[compio::test]
async fn migrating_a_polled_request_and_body_between_threads_works() {
    migrate(client()).await;
    migrate(
        CyperClient::builder()
            .configure(|c| c.no_proxy())
            .build()
            .unwrap(),
    )
    .await;
}

async fn migrate(http: CyperClient) {
    let (body_polled, unblock_body) = std::sync::mpsc::channel();
    let (ready, sent) = oneshot::channel();
    let (release, gate) = std::sync::mpsc::channel();
    let (url, worker) = server(move |listener| {
        let mut socket = accept(&listener);
        request(&mut socket);
        ready.send(()).unwrap();
        gate.recv_timeout(Duration::from_secs(4)).unwrap();
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 5\r\n\r\n")
            .unwrap();
        unblock_body.recv_timeout(Duration::from_secs(4)).unwrap();
        socket.write_all(b"first").unwrap();
        let mut socket = accept(&listener);
        request(&mut socket);
        reply(&mut socket, "200 OK", "", b"second");
    });
    let mut future = Box::pin(http.send(get(&url)));
    assert!(poll!(&mut future).is_pending());
    timeout(Duration::from_secs(3), sent)
        .await
        .unwrap()
        .unwrap();
    let other = http.clone();
    let (done, received) = oneshot::channel();
    let poller = thread::spawn(move || {
        release.send(()).unwrap();
        futures::executor::block_on(async move {
            let mut body = future.await.unwrap().into_body();
            assert!(poll!(&mut body).is_pending());
            body_polled.send(()).unwrap();
            let stream = other.send_streaming(get(&url)).await.unwrap().into_body();
            done.send((body, stream))
                .unwrap_or_else(|_| panic!("receiver dropped"));
        })
    });
    let (body, mut stream) = timeout(Duration::from_secs(4), received)
        .await
        .unwrap()
        .unwrap();
    poller.join().unwrap();
    assert_eq!(body.await.unwrap(), "first");
    assert_eq!(stream.next().await.unwrap().unwrap(), "second");
    assert!(stream.next().await.is_none());
    worker.join().unwrap();
}

#[test]
fn stopped_runtime_returns_an_error_instead_of_hanging() {
    let handle = Runtime::new().unwrap().block_on(async { client() });
    Runtime::new().unwrap().block_on(async {
        let result = timeout(
            Duration::from_secs(1),
            handle.send(get("http://127.0.0.1:1/")),
        )
        .await
        .unwrap();
        assert!(matches!(result, Err(Error::Permanent(_))));
    });
}

#[compio::test]
async fn http2_cancels_one_stream_and_keeps_its_peer_alive() {
    use compio::net::TcpListener;
    use std::future::poll_fn;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (done, received) = oneshot::channel();
    let peer = async {
        let (socket, _) = listener.accept().await.unwrap();
        // PollFd implements the I/O traits h2 expects while Compio drives the socket.
        let io = socket.into_poll_fd().unwrap();
        let mut conn = h2::server::handshake(io).await.unwrap();
        let (first, mut send) = conn.accept().await.unwrap().unwrap();
        assert_eq!(first.uri().path(), "/old");
        let mut old = send.send_response(Response::new(()), false).unwrap();
        old.send_data(Bytes::from_static(b"old"), false).unwrap();
        let (second, mut send) = conn.accept().await.unwrap().unwrap();
        assert_eq!(second.uri().path(), "/new");
        let mut new = send.send_response(Response::new(()), false).unwrap();
        let reason = poll_fn(|cx| {
            assert!(conn.poll_closed(cx).is_pending());
            old.poll_reset(cx)
        })
        .await
        .unwrap();
        assert_eq!(reason, h2::Reason::CANCEL);
        new.send_data(Bytes::from_static(b"new"), true).unwrap();
        let mut received = received;
        poll_fn(|cx| {
            assert!(conn.poll_closed(cx).is_pending());
            std::pin::Pin::new(&mut received).poll(cx)
        })
        .await
        .unwrap();
    };
    // Keep the pool alive until the peer observes the acknowledgement.
    // Otherwise normal shutdown can race its last poll_closed check.
    let http = CyperClient::builder()
        .configure(|c| c.no_proxy().http2_prior_knowledge())
        .build()
        .unwrap();
    let consumer = async {
        let response = http
            .send_streaming(get(&format!("{base}/old")))
            .await
            .unwrap();
        assert_eq!(response.version(), http::Version::HTTP_2);
        let mut old = response.into_body();
        assert_eq!(old.next().await.unwrap().unwrap(), "old");
        let new = http.send(get(&format!("{base}/new"))).await.unwrap();
        assert_eq!(new.version(), http::Version::HTTP_2);
        thread::spawn(move || drop(old)).join().unwrap();
        assert_eq!(new.into_body().await.unwrap(), "new");
        done.send(()).unwrap();
    };
    timeout(
        Duration::from_secs(4),
        futures::future::join(peer, consumer),
    )
    .await
    .unwrap();
}

#[compio::test]
async fn dropping_a_rig_generation_closes_it_before_the_next_article() {
    use rig::streaming::{Item, StreamEvent};

    let (cancelled, observed) = oneshot::channel();
    let (url, worker) = server(move |listener| {
        let mut old = accept(&listener);
        let (_, old_request) = request(&mut old);
        let json: serde_json::Value = serde_json::from_slice(&old_request).unwrap();
        assert_eq!(json["stream"], true);
        old.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap();
        chunk(&mut old, b"data: {\"id\":\"old\",\"object\":\"chat.completion.chunk\",\"model\":\"gpt-4o-mini\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"old\"}}]}\n\n");
        closed(&mut old);
        cancelled.send(()).unwrap();

        let mut new = accept(&listener);
        let (_, next_request) = request(&mut new);
        let text = String::from_utf8(next_request).unwrap();
        assert!(text.contains("article B"));
        assert!(!text.contains("article A"));
        reply(&mut new, "200 OK", "Content-Type: application/json\r\n",
            br#"{"id":"new","object":"chat.completion","model":"gpt-4o-mini","created":1,"choices":[{"index":0,"message":{"role":"assistant","content":"fresh"},"finish_reason":"stop"}]}"#);
    });
    let http = CyperClient::builder()
        .configure(|c| c.no_proxy())
        .max_in_flight(NonZeroUsize::MIN)
        .build()
        .unwrap();
    let model = OpenAIConfig::new("local")
        .with_base_url(url)
        .connect(http)
        .chat("gpt-4o-mini");
    timeout(Duration::from_secs(4), async {
        let mut old = model.stream("article A").unwrap();
        loop {
            if let Item::Event(StreamEvent::Text { text, .. }) = old.next().await.unwrap().unwrap()
            {
                assert_eq!(text, "old");
                break;
            }
        }
        drop(old);
        observed.await.unwrap();
        let next = model.call("article B").await.unwrap();
        assert_eq!(next.text(), "fresh");
    })
    .await
    .unwrap();
    worker.join().unwrap();
}

#[compio::test]
async fn local_resolver_is_used_and_freed_on_its_owner_after_foreign_drop() {
    use futures::Stream;
    use std::{
        cell::Cell,
        net::{IpAddr, Ipv4Addr},
        rc::Rc,
        thread::ThreadId,
    };

    struct Resolver {
        calls: Rc<Cell<usize>>,
        owner: ThreadId,
        dropped: Option<oneshot::Sender<ThreadId>>,
    }

    impl cyper::resolve::Resolve for Resolver {
        type Err = cyper::Error;
        async fn resolve(
            &self,
            uri: &http::Uri,
        ) -> Result<impl Stream<Item = IpAddr> + '_, Self::Err> {
            assert_eq!(thread::current().id(), self.owner);
            assert_eq!(uri.host(), Some("rig.local.test"));
            self.calls.set(self.calls.get() + 1);
            Ok(futures::stream::iter([IpAddr::V4(Ipv4Addr::LOCALHOST)]))
        }
    }

    impl Drop for Resolver {
        fn drop(&mut self) {
            let _ = self.dropped.take().unwrap().send(thread::current().id());
        }
    }

    let owner = thread::current().id();
    let calls = Rc::new(Cell::new(0));
    let (dropped, released) = oneshot::channel();
    let resolver = Resolver {
        calls: calls.clone(),
        owner,
        dropped: Some(dropped),
    };
    let http = CyperClient::builder()
        .configure(|b| b.no_proxy().custom_resolver(resolver))
        .build()
        .unwrap();
    let (url, worker) = server(|listener| {
        let mut socket = accept(&listener);
        request(&mut socket);
        reply(&mut socket, "200 OK", "Connection: close\r\n", b"ok");
    });
    let caller = thread::spawn(move || {
        futures::executor::block_on(async move {
            let request = get(&url.replace("127.0.0.1", "rig.local.test"));
            let body = http.send(request).await.unwrap().into_body();
            drop(http);
            assert_eq!(body.await.unwrap(), "ok");
        });
    });
    assert_eq!(
        timeout(Duration::from_secs(4), released)
            .await
            .unwrap()
            .unwrap(),
        owner
    );
    assert_eq!(calls.get(), 1);
    caller.join().unwrap();
    worker.join().unwrap();
}

#[compio::test]
async fn multipart_and_unary_response_keep_large_binary_content() {
    let data = (0u8..=255)
        .cycle()
        .take(512 * 1024 + 13)
        .collect::<Vec<_>>();
    let expected = data.clone();
    let (url, peer) = server(move |listener| {
        let mut socket = accept(&listener);
        let (head, bytes) = request(&mut socket);
        let mime = head
            .lines()
            .find_map(|line| {
                let (key, value) = line.split_once(':')?;
                key.eq_ignore_ascii_case("content-type")
                    .then(|| value.trim().parse::<mime::Mime>().unwrap())
            })
            .unwrap();
        let boundary = mime.get_param(mime::BOUNDARY).unwrap().as_str();
        assert!(!boundary.is_empty());
        let header = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"音频.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        );
        let trailer = format!("\r\n--{boundary}--\r\n");
        let file = bytes
            .strip_prefix(header.as_bytes())
            .unwrap()
            .strip_suffix(trailer.as_bytes())
            .unwrap();
        assert_eq!(file.len(), expected.len());
        assert!(file == expected);
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
            .unwrap();
        for part in file.chunks(16_381) {
            chunk(&mut socket, part);
        }
        chunk(&mut socket, b"");
    });
    let form = MultipartForm::new().file(
        "file",
        "音频.bin",
        "application/octet-stream".parse().unwrap(),
        Bytes::from(data.clone()),
    );
    let request = Request::post(url).body(form).unwrap();
    let result = client()
        .send_multipart(request)
        .await
        .unwrap()
        .into_body()
        .await
        .unwrap();
    assert_eq!(result.len(), data.len());
    assert!(result == data);
    peer.join().unwrap();
}

#[compio::test]
async fn waiting_for_a_partial_error_body_is_cancellable() {
    let (ready, sent) = oneshot::channel();
    let (url, peer) = server(move |listener| {
        let mut socket = accept(&listener);
        request(&mut socket);
        socket
            .write_all(b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 200\r\n\r\npartial")
            .unwrap();
        ready.send(()).unwrap();
        closed(&mut socket);
        let mut after = accept(&listener);
        request(&mut after);
        reply(&mut after, "200 OK", "", b"restored");
    });
    let http = CyperClient::builder()
        .configure(|b| b.no_proxy())
        .max_in_flight(NonZeroUsize::MIN)
        .io_timeout(Duration::from_secs(20))
        .build()
        .unwrap();
    timeout(Duration::from_secs(4), async {
        let mut sending = Box::pin(http.send_streaming(get(&url)));
        assert!(poll!(&mut sending).is_pending());
        sent.await.unwrap();
        assert!(
            timeout(Duration::from_millis(35), &mut sending)
                .await
                .is_err()
        );
        drop(sending);
        let next = http.send(get(&url)).await.unwrap();
        assert_eq!(next.into_body().await.unwrap(), "restored");
    })
    .await
    .unwrap();
    peer.join().unwrap();
}

#[compio::test]
async fn transport_error_without_headers_is_retryable_and_does_not_poison_pool() {
    let (url, peer) = server(|listener| {
        let mut interrupted = accept(&listener);
        request(&mut interrupted);
        drop(interrupted);
        let mut next = accept(&listener);
        request(&mut next);
        reply(&mut next, "200 OK", "", b"ok");
    });
    let http = client();
    let err = http.send(get(&url)).await.err().unwrap();
    assert!(err.is_transient());
    assert!(err.non_success_status().is_none());
    assert!(std::error::Error::source(&err).is_some());
    assert_eq!(
        http.send(get(&url))
            .await
            .unwrap()
            .into_body()
            .await
            .unwrap(),
        "ok"
    );
    peer.join().unwrap();
}
