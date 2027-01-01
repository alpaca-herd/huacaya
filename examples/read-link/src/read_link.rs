//! A Rig agent reads a real HTTP response into thread-local application state.
//! No API key, external website or background runtime is needed.

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    thread::{self, ThreadId},
    time::Duration,
};

use super::{
    api::{
        AgentBuilder,
        providers::openai::OpenAIConfig,
        tool::{ToolContext, ToolExecutionError},
    },
    fetch, peer,
    tools::{LocalTool, ToolProxy},
};
use compio::{net::TcpListener, runtime::Runtime, time::timeout};
use futures::join;
use rig_cyper::CyperClient;
use serde::Deserialize;
use serde_json::{Value, json};

struct Article {
    url: String,
}

struct AppState {
    articles: Vec<Article>,
    selected: usize,
    cache: HashMap<usize, String>,
    owner: ThreadId,
}

struct ReadLink {
    state: Rc<RefCell<AppState>>,
    http: CyperClient,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    id: usize,
}

impl LocalTool for ReadLink {
    const NAME: &'static str = "read_link";
    type Args = ReadArgs;
    type Output = String;

    fn description(&self) -> String {
        "Read a known article by its numeric ID".into()
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"id": {"type": "integer", "minimum": 0}},
            "required": ["id"],
            "additionalProperties": false
        })
    }

    async fn call(
        &self,
        _: &mut ToolContext,
        ReadArgs { id }: ReadArgs,
    ) -> Result<String, ToolExecutionError> {
        // Only the host supplies URLs. The model can select an existing ID.
        let state = Rc::clone(&self.state);
        let url = {
            let app = state.borrow();
            assert_eq!(app.owner, thread::current().id());
            app.articles
                .get(id)
                .ok_or_else(|| ToolExecutionError::invalid_args("unknown article ID"))?
                .url
                .clone()
        };

        // No Ref or RefMut survives this await. The Rc itself does.
        let bytes = fetch(&self.http, &url).await.map_err(|error| {
            ToolExecutionError::network("could not fetch article")
                .with_retryable(error.is_transient())
                .with_source(error)
        })?;
        let content = String::from_utf8(bytes.to_vec()).map_err(ToolExecutionError::from_error)?;

        let mut app = state.borrow_mut();
        assert_eq!(app.owner, thread::current().id());
        if app
            .articles
            .get(id)
            .is_none_or(|article| article.url != url)
        {
            return Err(ToolExecutionError::cancelled(
                "article changed while reading",
            ));
        }
        app.cache.insert(id, content.clone());
        Ok(content)
    }
}

async fn demo() {
    let model = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let site = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = site.local_addr().unwrap();
    let body = format!("文章正文 · {}", host.port());
    let state = Rc::new(RefCell::new(AppState {
        articles: vec![
            Article {
                url: format!("http://{host}/article/0"),
            },
            Article {
                url: format!("http://{host}/article/1"),
            },
        ],
        selected: 0,
        cache: HashMap::new(),
        owner: thread::current().id(),
    }));
    let http = CyperClient::builder()
        .configure(|b| b.no_proxy())
        .build()
        .unwrap();
    let reader = ReadLink {
        state: state.clone(),
        http: http.clone(),
    };
    #[cfg(test)]
    tests::check_futures(&reader);
    let proxy = ToolProxy::new(reader).unwrap();
    let chat = OpenAIConfig::new("offline-demo")
        .with_base_url(format!("http://{}/v1", model.local_addr().unwrap()))
        .connect(http)
        .chat("gpt-4o-mini");
    let agent = AgentBuilder::new(chat).tool(proxy).build();

    let article = async {
        let (socket, _) = peer::request(&site, "GET /article/0 HTTP/1.1").await;
        // The tool has submitted its request. The peer has sent no bytes yet.
        // The host must be able to change the selection in that interval.
        {
            let mut app = state
                .try_borrow_mut()
                .expect("borrow held across network I/O");
            assert!(app.cache.is_empty());
            app.selected = 1;
        }
        println!("GET /article/0 pending · selected 0 → 1 · cache empty");
        peer::reply(socket, "text/plain; charset=utf-8", &body).await;
    };
    let (reply, (), ()) = join!(
        async {
            agent
                .prompt("Read article 0.")
                .max_turns(2)
                .await
                .expect("Rig prompt")
        },
        peer::model(&model, &body),
        article,
    );
    let answer = reply.output();
    let app = state.borrow();
    assert_eq!(app.selected, 1);
    assert_eq!(app.cache.len(), 1);
    assert_eq!(app.cache.get(&0), Some(&body));
    assert_eq!(answer, body);
    println!("cache[0] = {answer} · Rig tool_call_id = article-call");
    println!(
        "Compio {:?} · owner {:?}",
        Runtime::current().driver_type(),
        app.owner
    );
}

pub async fn run() {
    timeout(Duration::from_secs(10), demo())
        .await
        .expect("local demo timed out");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::tool::Tool;
    use static_assertions::{assert_impl_all, assert_not_impl_any};

    assert_not_impl_any!(ReadLink: Send, Sync);
    assert_impl_all!(ToolProxy<ReadLink>: Tool, Send, Sync, Clone);

    // There is exactly one applicable marker only for a !Send type.
    trait LocalOnly<Marker> {
        fn check_local(&self) {}
    }
    impl<T> LocalOnly<()> for T {}
    impl<T: Send> LocalOnly<u8> for T {}

    pub(super) fn check_futures(reader: &ReadLink) {
        fn check_send(_: impl Future + Send) {}
        check_send(fetch(&reader.http, "http://127.0.0.1/"));
        let mut context = ToolContext::new();
        reader.call(&mut context, ReadArgs { id: 0 }).check_local();
    }

    #[compio::test]
    async fn agent_reads_article_while_host_can_edit_state() {
        run().await;
    }
}
