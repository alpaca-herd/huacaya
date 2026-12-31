//! Stream one prompt using an explicitly configured Chat Completions endpoint.
use std::{
    env,
    io::{self, Write},
    time::Duration,
};

use futures::StreamExt;
use rig::{
    providers::openai::OpenAIConfig,
    streaming::{Item, StreamEvent},
};
use rig_cyper::CyperClient;

#[compio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let prompt = env::args().nth(1).ok_or("provide a prompt argument")?;
    let model = env::var("OPENAI_MODEL")?;
    let config = OpenAIConfig::from_env()?;
    let http = CyperClient::builder()
        .io_timeout(Duration::from_secs(90))
        .build()?;
    let mut stream = config.connect(http).chat(model).stream(prompt)?;
    while let Some(event) = stream.next().await {
        if let Item::Event(StreamEvent::Text { text, .. }) = event? {
            print!("{text}");
            io::stdout().flush()?;
        }
    }
    stream.finish().await?;
    println!();
    Ok(())
}
