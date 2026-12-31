use std::io::Write;

use super::{client, tcp::*};
use futures::StreamExt;
use rig_http_048::http_client::{
    Bytes, DynHttpClient, Error, HttpClientExt, MultipartForm, NoRedirects, Request, RequestBody,
    Response, ResponseBody, reject_non_success,
};

#[compio::test]
async fn every_status_is_a_response_and_rig_rejects_it() {
    fn contract(_: impl Future<Output = Result<Response<ResponseBody>, Error>> + Send + 'static) {}
    let http = client();
    contract(http.send(Request::new(Bytes::new().into())));
    let http = DynHttpClient::new(http);
    let (url, worker) = server(|listener| {
        for status in ["302 Found", "429 Too Many Requests"] {
            let mut socket = accept(&listener);
            request(&mut socket);
            reply(
                &mut socket,
                status,
                "Connection: close\r\nLocation: /elsewhere\r\nRetry-After: 3\r\n",
                b"details",
            );
        }
    });
    for code in [302, 429] {
        let req = Request::get(&url)
            .extension(NoRedirects)
            .body(RequestBody::Bytes(Bytes::new()))
            .unwrap();
        let response = http.send(req).await.unwrap();
        assert_eq!(response.status(), code);
        assert_eq!(response.headers()["retry-after"], "3");
        let error = reject_non_success(response).await.err().unwrap();
        assert_eq!(error.non_success_status().unwrap(), code);
        assert_eq!(error.non_success_body(), Some("details"));
        assert_eq!(error.is_transient(), code == 429);
    }
    worker.join().unwrap();
}

#[compio::test]
async fn multipart_request_and_lazy_stream_work_together() {
    let (release, gate) = std::sync::mpsc::channel();
    let (url, worker) = server(move |listener| {
        let mut socket = accept(&listener);
        let (head, body) = request(&mut socket);
        assert!(head.contains("multipart/form-data"));
        assert!(body.windows(4).any(|b| b == b"\x00abc"));
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
            .unwrap();
        gate.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        chunk(&mut socket, b"first");
        chunk(&mut socket, b"second");
        chunk(&mut socket, b"");
    });
    let form = MultipartForm::new().file(
        "data",
        "data.bin",
        "application/octet-stream".parse().unwrap(),
        Bytes::from_static(b"\0abc"),
    );
    let req = Request::post(url)
        .body(RequestBody::Multipart(form))
        .unwrap();
    let mut response = client().send(req).await.unwrap().into_body();
    release.send(()).unwrap();
    let mut result = response.next().await.unwrap().unwrap().to_vec();
    result.extend_from_slice(&response.read_all().await.unwrap());
    assert_eq!(result, b"firstsecond");
    worker.join().unwrap();
}

#[compio::test]
async fn bounded_read_abandons_the_unfinished_body_and_releases_the_slot() {
    use rig_http_048::http_client::BodyEnd;
    use std::{
        io::{ErrorKind, Read},
        num::NonZeroUsize,
        time::Duration,
    };
    let (url, peer) = server(|listener| {
        let mut first = accept(&listener);
        request(&mut first);
        first
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 500\r\n\r\nabcdef")
            .unwrap();
        match first.read(&mut [0]) {
            Ok(0) => {}
            Err(e) if e.kind() == ErrorKind::ConnectionReset => {}
            other => panic!("bounded read retained its socket: {other:?}"),
        }
        let mut next = accept(&listener);
        request(&mut next);
        reply(&mut next, "200 OK", "", b"second");
    });
    let http = rig_cyper::CyperClient::builder()
        .configure(|b| b.no_proxy())
        .max_in_flight(NonZeroUsize::MIN)
        .build()
        .unwrap();
    let get = || {
        Request::get(&url)
            .body(RequestBody::Bytes(Bytes::new()))
            .unwrap()
    };
    compio::time::timeout(Duration::from_secs(4), async {
        let result = http
            .send(get())
            .await
            .unwrap()
            .into_body()
            .read_bounded(3)
            .await;
        assert_eq!(result.bytes, "abc");
        assert!(matches!(result.end, BodyEnd::Truncated));
        let next = http
            .send(get())
            .await
            .unwrap()
            .into_body()
            .read_all()
            .await
            .unwrap();
        assert_eq!(next, "second");
    })
    .await
    .unwrap();
    peer.join().unwrap();
}
