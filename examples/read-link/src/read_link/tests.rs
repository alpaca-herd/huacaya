use super::*;
use crate::api::tool::{Tool, ToolErrorKind};
use compio::io::{AsyncRead, AsyncWriteExt};
use futures::{
    channel::oneshot,
    executor::block_on,
    future::{Either, select},
};
use static_assertions::{assert_impl_all, assert_not_impl_any};

assert_not_impl_any!(ReadLink: Send, Sync);
assert_impl_all!(ToolProxy<ReadLink>: Tool, Send, Sync, Clone);

// There is exactly one applicable marker only for a !Send type.
trait LocalOnly<Marker> {
    fn check_local(&self) {}
}
impl<T> LocalOnly<()> for T {}
impl<T: Send> LocalOnly<u8> for T {}

#[compio::test]
async fn only_the_local_future_is_not_send() {
    let reader = reader("127.0.0.1:1".parse().unwrap());
    fn check_send(_: impl Future + Send) {}
    check_send(fetch(&reader.http, "http://127.0.0.1/"));
    let mut context = ToolContext::new();
    reader.call(&mut context, ReadArgs { id: 0 }).check_local();
    let proxy = ToolProxy::new(reader).unwrap();
    check_send(proxy.call(&mut context, ReadArgs { id: 0 }));
}

#[compio::test]
async fn agent_reads_article_while_host_can_edit_state() {
    run().await;
}

const GET: &str = "GET /article/0 HTTP/1.1";
const DEADLINE: Duration = Duration::from_secs(8);

async fn read(proxy: &ToolProxy<ReadLink>, id: usize) -> Result<String, ToolExecutionError> {
    proxy.call(&mut ToolContext::new(), ReadArgs { id }).await
}

#[compio::test]
async fn dropping_the_agent_prompt_closes_the_get_and_releases_the_slot() {
    timeout(DEADLINE, async {
        let model = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let site = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let reader = reader(site.local_addr().unwrap());
        let state = reader.state.clone();
        let chat = OpenAIConfig::new("offline-demo")
            .with_base_url(format!("http://{}/v1", model.local_addr().unwrap()))
            .connect(reader.http.clone())
            .chat("gpt-4o-mini");
        let proxy = ToolProxy::new(reader).unwrap();
        let agent = AgentBuilder::new(chat).tool(proxy.clone()).build();
        let pending = Box::pin(async { agent.prompt("Read article 0.").max_turns(2).await });
        let stalled = Box::pin(async {
            peer::request_article(&model).await;
            let (mut socket, _) = peer::request(&site, GET).await;
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 500\r\n\r\npartial")
                .await
                .unwrap();
            socket
        });
        let Either::Left((mut socket, pending)) = select(stalled, pending).await else {
            panic!("agent finished before getting a complete article")
        };
        drop(pending);
        match socket.read(Vec::with_capacity(1)).await.0 {
            Ok(0) => (),
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => (),
            other => panic!("expected the client to close the unfinished response: {other:?}"),
        }
        assert!(state.borrow().cache.is_empty());

        let (second, ()) = join!(read(&proxy, 1), async {
            let (socket, _) = peer::request(&site, "GET /article/1 HTTP/1.1").await;
            peer::reply(socket, "text/plain", "fresh").await;
        });
        assert_eq!(second.unwrap(), "fresh");
        assert_eq!(state.borrow().cache, HashMap::from([(1, "fresh".into())]));
    })
    .await
    .unwrap();
}

#[compio::test]
async fn a_replaced_article_and_http_failures_never_fill_the_cache() {
    timeout(DEADLINE, async {
        let site = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let reader = reader(site.local_addr().unwrap());
        let state = reader.state.clone();
        let proxy = ToolProxy::new(reader).unwrap();

        let invalid = read(&proxy, usize::MAX).await.unwrap_err();
        assert_eq!(invalid.kind(), ToolErrorKind::InvalidArgs);

        let (failure, ()) = join!(read(&proxy, 0), async {
            let (mut socket, _) = peer::request(&site, GET).await;
            socket.write_all(b"HTTP/1.1 503 Unavailable\r\nContent-Length: 6\r\nConnection: close\r\n\r\nsecret").await.unwrap();
        });
        let failure = failure.unwrap_err();
        assert_eq!(failure.kind(), ToolErrorKind::Network);
        assert_eq!(failure.model_feedback(), Some("could not fetch article"));
        assert_eq!(failure.retryable(), Some(true));
        let source = failure.downcast_ref::<crate::api::http_client::Error>().unwrap();
        assert_eq!(source.non_success_status().unwrap(), 503);

        let (stale, ()) = join!(read(&proxy, 0), async {
            let (socket, _) = peer::request(&site, GET).await;
            state.borrow_mut().articles.swap(0, 1);
            peer::reply(socket, "text/plain", "stale").await;
        });
        assert_eq!(stale.unwrap_err().kind(), ToolErrorKind::Cancelled);
        assert!(state.borrow().cache.is_empty());
    }).await.unwrap();
}

#[compio::test]
async fn agent_on_another_thread_uses_the_original_local_state() {
    timeout(DEADLINE, async {
        let model = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let site = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let reader = reader(site.local_addr().unwrap());
        let state = reader.state.clone();
        let owner = thread::current().id();
        let http = reader.http.clone();
        let proxy = ToolProxy::new(reader).unwrap();
        let base = format!("http://{}/v1", model.local_addr().unwrap());
        let (tx, rx) = oneshot::channel();
        let worker = thread::spawn(move || {
            assert_ne!(thread::current().id(), owner);
            assert!(Runtime::try_current().is_none());
            let chat = OpenAIConfig::new("offline-demo")
                .with_base_url(base)
                .connect(http)
                .chat("gpt-4o-mini");
            let agent = AgentBuilder::new(chat).tool(proxy).build();
            let reply =
                block_on(async { agent.prompt("Read article 0.").max_turns(2).await }).unwrap();
            tx.send(reply.output()).unwrap();
        });
        let (answer, (), ()) = join!(
            async { rx.await.unwrap() },
            peer::model(&model, "local"),
            async {
                let (socket, _) = peer::request(&site, GET).await;
                state.try_borrow_mut().unwrap().selected = 1;
                peer::reply(socket, "text/plain", "local").await;
            }
        );
        worker.join().unwrap();
        assert_eq!(answer, "local");
        assert_eq!(state.borrow().selected, 1);
        assert_eq!(state.borrow().cache, HashMap::from([(0, "local".into())]));
    })
    .await
    .unwrap();
}
