//! Consume rig-cyper as a standalone dependency of the 0.48 release candidate.
#[path = "../../../crates/rig-cyper/examples/support/model.rs"]
mod model;
#[path = "../../../crates/rig-cyper/examples/support/tcp.rs"]
mod tcp;

use futures_util::StreamExt;
use rig::{
    AgentBuilder,
    message::ToolName,
    providers::openai::OpenAIConfig,
    streaming::{Item, StreamEvent},
    tool::{DynamicTool, ToolOutput},
};
use serde_json::json;

fn main() {
    compio::runtime::Runtime::new().unwrap().block_on(async {
        let (consumed, gate) = std::sync::mpsc::channel();
        let (base, server) = tcp::server(move |listener| model::serve(listener, gate));
        let client = rig_cyper::CyperClient::builder().configure(|c| c.no_proxy()).build().unwrap();
        let chat = OpenAIConfig::new("local-demo").with_base_url(format!("{base}/v1"))
            .connect(client).chat("gpt-4o-mini");
        assert_eq!(chat.call("请总结文章").await.unwrap().text(), "文章摘要");
        let mut stream = chat.stream("请分段回答").unwrap();
        let mut text = String::new();
        while let Some(item) = stream.next().await {
            if let Item::Event(StreamEvent::Text { text: part, .. }) = item.unwrap() {
                text.push_str(&part);
                if text == "流" {
                    consumed.send(()).unwrap();
                }
            }
        }
        assert_eq!(text, "流式回复");
        assert_eq!(stream.finish().await.unwrap().text(), text);
        let add = DynamicTool::new(ToolName::new("add").unwrap(), "Add two integers.",
            json!({"type":"object","properties":{"a":{"type":"integer"},"b":{"type":"integer"}},"required":["a","b"]}),
            |args| Box::pin(async move {
                let sum = args["a"].as_i64().unwrap() + args["b"].as_i64().unwrap();
                Ok(ToolOutput::json(json!(sum)))
            }),
        );
        let agent = AgentBuilder::new(chat).tool(add).max_turns(2).build();
        assert_eq!(agent.prompt("请计算 17 + 25").await.unwrap().output(), "17 + 25 = 42");
        server.join().unwrap();
    });
}

#[test]
fn rc_model_stream_and_agent() {
    main();
}
