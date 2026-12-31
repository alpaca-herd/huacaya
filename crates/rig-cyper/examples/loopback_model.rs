//! Consumer driven by scripts/local_model.py for both supported versions of Rig.
//! Only accepts a loopback port. No real provider credentials are read.
use std::{env, error::Error, time::Duration};

use compio::runtime::Runtime;
use futures_util::StreamExt;
use rig::{
    AgentBuilder,
    providers::openai::OpenAIConfig,
    streaming::{Item, StreamEvent},
};
use rig_cyper::CyperClient;
use serde_json::json;

fn main() -> Result<(), Box<dyn Error>> {
    let port: u16 = env::args().nth(1).ok_or("expected local port")?.parse()?;
    let prompt = env::args().nth(2).ok_or("expected test prompt")?;
    let runtime = Runtime::new()?;
    runtime.block_on(async {
        for timed in [false, true] {
            let mut builder = CyperClient::builder().configure(|c| c.no_proxy());
            if timed {
                builder = builder.io_timeout(Duration::from_secs(15));
            }
            let chat = OpenAIConfig::new("offline-fixture")
                .with_base_url(format!("https://127.0.0.1:{port}/v1"))
                .connect(builder.build()?)
                .chat("local-gpt2");
            let ordinary = chat.call(prompt.as_str()).await?.text();
            let mut stream = chat.stream(prompt.as_str())?;
            let mut streamed = String::new();
            let mut events = 0;
            while let Some(item) = stream.next().await {
                if let Item::Event(StreamEvent::Text { text, .. }) = item? {
                    events += 1;
                    streamed.push_str(&text);
                }
            }
            let final_text = stream.finish().await?.text();
            let agent = AgentBuilder::new(chat).build();
            let output = agent.prompt(prompt.as_str()).await?.output();
            assert!(events > 1 && !ordinary.is_empty());
            assert_eq!(ordinary, streamed);
            assert_eq!(streamed, final_text);
            assert_eq!(ordinary, output);
            println!(
                "{}",
                json!({
                    "driver": format!("{:?}", runtime.driver_type()),
                    "timed": timed, "events": events, "text": ordinary
                })
            );
        }
        Ok(())
    })
}
