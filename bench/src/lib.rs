//! Linux loopback comparison. Each sample is one HTTP stream or a full two-turn Agent run.
#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use futures::{Stream, StreamExt, future::join_all, stream};
use rig::{
    AgentBuilder,
    http_client::{Bytes, HttpClientExt, Request},
    message::ToolName,
    providers::openai::OpenAIConfig,
    tool::{DynamicTool, ToolOutput},
};
use rustix::time::{ClockId, clock_gettime};
use serde_json::json;

pub struct Config {
    pub base: String,
    pub workload: String,
    n: usize,
    concurrency: usize,
}

impl Config {
    pub fn args() -> Self {
        let mut args = std::env::args().skip(1);
        let port = args.next().unwrap().parse::<u16>().unwrap();
        let workload = args.next().unwrap();
        let n = args.next().unwrap().parse().unwrap();
        let concurrency = args.next().unwrap().parse().unwrap();
        assert!(n > 0 && (1..=64).contains(&concurrency));
        Self {
            base: format!("http://127.0.0.1:{port}"),
            workload,
            n,
            concurrency,
        }
    }
}

fn cpu() -> Duration {
    let t = clock_gettime(ClockId::ProcessCPUTime);
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

fn memory(field: &str) -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix(field))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn percentile(sorted: &[u128], pct: usize) -> u128 {
    sorted[(sorted.len() * pct).div_ceil(100) - 1]
}

async fn measure<F: Future<Output = Option<Duration>>>(cfg: &Config, run: impl Fn() -> F) {
    let batch = |n| {
        stream::iter(0..n)
            .map(|_| async {
                let start = Instant::now();
                let first = run().await;
                (first, start.elapsed())
            })
            .buffer_unordered(cfg.concurrency)
            .collect::<Vec<_>>()
    };
    let _ = batch(cfg.concurrency * 2).await;
    let before = cpu();
    let start = Instant::now();
    let samples = batch(cfg.n).await;
    let wall = start.elapsed();
    let used = cpu() - before;
    let mut total: Vec<_> = samples.iter().map(|(_, t)| t.as_micros()).collect();
    let mut first: Vec<_> = samples
        .iter()
        .filter_map(|(t, _)| t.map(|d| d.as_micros()))
        .collect();
    total.sort_unstable();
    first.sort_unstable();
    println!(
        "{}",
        json!({
            "first_p50_us": (!first.is_empty()).then(|| percentile(&first, 50)),
            "first_p99_us": (!first.is_empty()).then(|| percentile(&first, 99)),
            "p50_us": percentile(&total, 50), "p99_us": percentile(&total, 99),
            "cpu_us": used.as_micros(), "wall_us": wall.as_micros(),
            "rss_kib": memory("VmRSS:"), "peak_rss_kib": memory("VmHWM:"),
        })
    );
}

pub const PAYLOAD: &[u8] = &[b'x'; 512];

async fn consume<E: std::fmt::Debug>(
    start: Instant,
    mut body: impl Stream<Item = Result<Bytes, E>> + Unpin,
) -> Option<Duration> {
    let mut bytes = 0;
    let mut first = None;
    while let Some(item) = body.next().await {
        let chunk = item.unwrap();
        if !chunk.is_empty() {
            first.get_or_insert_with(|| start.elapsed());
            bytes += chunk.len();
        }
    }
    assert_eq!(bytes, 8 * 256);
    first
}

fn request(url: &str) -> Request<Bytes> {
    Request::post(url)
        .header("Content-Type", "application/octet-stream")
        .body(Bytes::from_static(PAYLOAD))
        .unwrap()
}

pub async fn run(http: impl HttpClientExt + 'static, cfg: Config, delay: impl Future<Output = ()>) {
    let url = format!("{}/{}", cfg.base, cfg.workload);
    match cfg.workload.as_str() {
        "stream" => {
            measure(&cfg, || async {
                let start = Instant::now();
                let res = http.send_streaming(request(&url)).await.unwrap();
                consume(start, res.into_body()).await
            })
            .await;
        }
        "tools" => {
            let chat = OpenAIConfig::new("local")
                .with_base_url(cfg.base.clone())
                .connect(http)
                .chat("gpt-4o-mini");
            let tools = ["add", "multiply"].into_iter().map(|name| DynamicTool::new(
                ToolName::new(name).unwrap(),
                "Calculate on small integers.",
                json!({"type":"object","properties":{"a":{"type":"integer"},"b":{"type":"integer"}},"required":["a","b"]}),
                move |args| Box::pin(async move {
                    let a = args["a"].as_i64().unwrap();
                    let b = args["b"].as_i64().unwrap();
                    let result = if name == "add" { a + b } else { a * b };
                    Ok(ToolOutput::json(json!(result)))
                }),
            )).collect();
            let agent = AgentBuilder::new(chat)
                .dynamic_tools(tools)
                .default_max_turns(2)
                .build();
            measure(&cfg, || async {
                let reply = agent.prompt("Add and multiply 6 and 7.").await.unwrap();
                assert_eq!(reply.output(), "13,42");
                None
            })
            .await;
        }
        "cancel" => {
            let bodies = join_all((0..cfg.concurrency).map(|_| async {
                let mut body = http
                    .send_streaming(request(&url))
                    .await
                    .unwrap()
                    .into_body();
                assert_eq!(body.next().await.unwrap().unwrap(), "open");
                body
            }))
            .await;
            drop(bodies);
            delay.await;
            let probe = http
                .send(request(&format!("{}/check", cfg.base)))
                .await
                .unwrap();
            let bytes = probe.into_body().await.unwrap();
            println!("{}", std::str::from_utf8(&bytes).unwrap());
        }
        _ => panic!("unknown workload"),
    }
}

// Baseline for the per-request forwarding cost. This does not implement Rig.
#[cfg(feature = "compio")]
pub async fn direct(cfg: Config) {
    let client = rig_cyper::cyper::Client::builder()
        .no_proxy()
        .redirect(rig_cyper::cyper::redirect::Policy::none())
        .build()
        .unwrap();
    let url = format!("{}/stream", cfg.base);
    measure(&cfg, || async {
        let start = Instant::now();
        let req = request(&url);
        let (parts, bytes) = req.into_parts();
        let response = client
            .request(parts.method, parts.uri.to_string())
            .unwrap()
            .version(parts.version)
            .headers(parts.headers)
            .body(bytes)
            .send()
            .await
            .unwrap();
        assert!(response.status().is_success());
        consume(start, response.bytes_stream()).await
    })
    .await;
}
