//! Run with the sibling Rig checkout. Only recorded response bytes are replayed.
#[path = "../examples/support/tcp.rs"]
mod tcp;

use compio::runtime::Runtime;
use futures_util::StreamExt;
use rig::{
    completion::CompletionRequest,
    providers::{anthropic::AnthropicConfig, gemini::GeminiConfig, openai::OpenAIConfig},
    streaming::{Item, StreamEvent},
};
use rig_cyper::CyperClient;
use std::{io::Write, process::Command, time::Duration};

const CASES: [(&str, &str, &str); 3] = [
    (
        "openai",
        "response_identity/responses_streaming_carries_identity",
        "streaming_grammar/parallel_tool_calls",
    ),
    (
        "anthropic",
        "streaming/input_tokens_agree_across_frames",
        "streaming_tools/streaming_tool_concurrency_emits_results_as_completed_but_persists_call_order",
    ),
    (
        "gemini",
        "response_identity/streaming_request_id_is_none_by_design",
        "streaming_grammar/parallel_function_calls",
    ),
];

// These six specific recordings use either a literal block or JSON string.
fn recorded(provider: &str, case: &str) -> String {
    // Cargo runs tests from the package directory. A shared target directory
    // can reuse a binary built from an identical copy at a different path.
    let checkout = std::env::current_dir()
        .expect("test working directory")
        .ancestors()
        .map(|p| p.join("参考文件/rig"))
        .find(|p| p.join(".git").is_dir())
        .expect("missing Rig source checkout");
    let object = format!("v0.47.2:crates/rig-cassette/fixtures/cassettes/{provider}/{case}.yaml");
    let output = Command::new("git")
        .current_dir(checkout)
        .args(["show", &object])
        .output()
        .unwrap();
    assert!(output.status.success(), "missing fixture {object}");
    let text = String::from_utf8(output.stdout).unwrap();
    let reply = text.split_once("\nthen:\n").unwrap().1;
    let body = reply.split_once("\n  body: ").unwrap().1;
    if let Some(block) = body.strip_prefix("|+\n") {
        block
            .lines()
            .take_while(|l| l.is_empty() || l.starts_with("    "))
            .map(|line| format!("{}\n", line.strip_prefix("    ").unwrap_or_default()))
            .collect()
    } else {
        serde_json::from_str(body.lines().next().unwrap()).unwrap()
    }
}

async fn replay(provider: &'static str, case: &str, tools: bool) {
    let frames = recorded(provider, case);
    let (url, peer) = tcp::server(move |listener| {
        for fragmented in [false, true] {
            let mut socket = tcp::accept(&listener);
            let (headers, _) = tcp::request(&mut socket);
            let path = headers.split_whitespace().nth(1).unwrap();
            match provider {
                "openai" => assert_eq!(path, "/v1/responses"),
                "anthropic" => assert_eq!(path, "/v1/messages"),
                "gemini" => {
                    assert!(path.contains(":streamGenerateContent") && path.contains("alt=sse"))
                }
                _ => unreachable!(),
            }
            let headers = "Connection: close\r\nContent-Type: text/event-stream\r\n";
            if fragmented {
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\n{headers}Transfer-Encoding: chunked\r\n\r\n"
                )
                .unwrap();
                for part in frames.as_bytes().chunks(37) {
                    tcp::chunk(&mut socket, part);
                }
                tcp::chunk(&mut socket, b"");
            } else {
                tcp::reply(&mut socket, "200 OK", headers, frames.as_bytes());
            }
        }
    });
    let http = CyperClient::builder()
        .configure(|b| b.no_proxy())
        .io_timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let model = match provider {
        "openai" => OpenAIConfig::new("fixture")
            .with_base_url(format!("{url}/v1"))
            .connect(http)
            .responses("gpt-4o-mini")
            .erase(),
        "anthropic" => AnthropicConfig::new("fixture")
            .with_base_url(url)
            .connect(http)
            .completion("claude-sonnet-4-6")
            .erase(),
        "gemini" => GeminiConfig::new("fixture")
            .with_base_url(url)
            .connect(http)
            .completion("gemini-2.5-flash")
            .erase(),
        _ => unreachable!(),
    };
    let mut previous = None;
    for _ in 0..2 {
        let mut stream = model
            .stream(CompletionRequest::new("local replay").max_tokens(128))
            .unwrap();
        let mut text = String::new();
        while let Some(item) = stream.next().await {
            if let Item::Event(StreamEvent::Text { text: part, .. }) = item.unwrap() {
                text.push_str(&part);
            }
        }
        let response = stream.finish().await.unwrap();
        assert_eq!(response.text(), text);
        let names: Vec<_> = response
            .tool_calls()
            .map(|call| {
                assert_eq!(call.function.arguments_value(), serde_json::json!({}));
                call.function.name.to_string()
            })
            .collect();
        if tools {
            assert_eq!(names, ["lookup_harbor_label", "lookup_orchard_label"]);
        } else {
            assert!(names.is_empty());
            if provider == "anthropic" {
                assert!(text.starts_with("A solar eclipse occurs") && text.ends_with(" the Sun"));
            } else {
                assert_eq!(text, "stream identity probe");
            }
        }
        let outcome = (text, names, response.usage.total_tokens);
        if let Some(first) = previous.replace(outcome.clone()) {
            assert_eq!(
                first, outcome,
                "{provider}: transport fragmentation changed the result"
            );
        }
    }
    peer.join().unwrap();
    println!("replayed {provider}/{case} with content length and chunked framing");
}

#[test]
#[ignore = "requires the adjacent Rig checkout and tag v0.47.2"]
fn replay_recorded_providers() {
    Runtime::new().unwrap().block_on(async {
        for (provider, text, tools) in CASES {
            replay(provider, text, false).await;
            replay(provider, tools, true).await;
        }
    });
}
