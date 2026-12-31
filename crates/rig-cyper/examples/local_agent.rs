//! Offline Compio + Rig demo. All HTTP traffic goes to the included loopback peer.
#[path = "support/model.rs"]
mod model;
#[path = "support/tcp.rs"]
mod tcp;

use std::{
    io::{self, Write},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
};

use futures::StreamExt;
use rig::{
    AgentBuilder,
    message::ToolName,
    providers::openai::OpenAIConfig,
    streaming::{Item, StreamEvent},
    tool::{DynamicTool, ToolExecutionError, ToolOutput},
};
use rig_cyper::CyperClient;
use serde_json::json;

fn check_runtime() {
    assert!(compio::runtime::Runtime::try_current().is_some());
    assert!(tokio::runtime::Handle::try_current().is_err());
}

#[compio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let http = CyperClient::builder().configure(|c| c.no_proxy()).build()?;
    demo(http).await
}

async fn demo(http: CyperClient) -> Result<(), Box<dyn std::error::Error>> {
    check_runtime();
    let (consumed, gate) = mpsc::channel();
    let (base, server) = tcp::server(move |listener| model::serve(listener, gate));
    let provider = OpenAIConfig::new("local-demo")
        .with_base_url(format!("{base}/v1"))
        .connect(http);
    let chat = provider.chat("gpt-4o-mini");
    let reply = chat.call("请总结文章").await?;
    check_runtime();
    assert_eq!(reply.text(), "文章摘要");
    println!("普通请求  {}", reply.text());

    let mut stream = chat.stream("请分段回答")?;
    let mut text = String::new();
    print!("流式请求  ");
    while let Some(item) = stream.next().await {
        check_runtime();
        if let Item::Event(StreamEvent::Text { text: part, .. }) = item? {
            print!("{part}");
            io::stdout().flush()?;
            text.push_str(&part);
            if text == "流" {
                consumed.send(())?;
            }
        }
    }
    println!();
    assert_eq!(text, "流式回复");
    assert_eq!(stream.finish().await?.text(), text);

    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let add = DynamicTool::new(
        ToolName::new("add")?,
        "Add two integers.",
        json!({"type":"object","properties":{"a":{"type":"integer"},"b":{"type":"integer"}},"required":["a","b"]}),
        move |args| {
            counter.fetch_add(1, Ordering::Relaxed);
            Box::pin(async move {
                check_runtime();
                let sum = args["a"]
                    .as_i64()
                    .zip(args["b"].as_i64())
                    .and_then(|(a, b)| a.checked_add(b))
                    .ok_or_else(|| {
                        ToolExecutionError::invalid_args("expected two small integers")
                    })?;
                Ok(ToolOutput::json(json!(sum)))
            })
        },
    );
    let agent = AgentBuilder::new(chat)
        .dynamic_tools(vec![add])
        .default_max_turns(2)
        .build();
    let answer = agent.prompt("请用工具计算 17 + 25").await?.output();
    check_runtime();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(answer, "17 + 25 = 42");
    server.join().expect("local peer failed");
    println!("工具调用  {answer}");
    println!(
        "Compio {:?}，未检测到当前 Tokio 运行时",
        compio::runtime::Runtime::current().driver_type()
    );
    Ok(())
}

#[test]
fn local_model_stream_and_agent() {
    main().unwrap();
}

#[compio::test]
async fn local_agent_with_compio_timeouts() {
    let http = CyperClient::builder()
        .configure(|c| c.no_proxy())
        .io_timeout(std::time::Duration::from_secs(4))
        .build()
        .unwrap();
    demo(http).await.unwrap();
}
