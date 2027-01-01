# rig-cyper

[English](README.md) · [简体中文](README_zh.md) · [Huacaya](https://github.com/alpaca-herd/huacaya)

Use Rig on a running Compio executor. `CyperClient` implements Rig's native HTTP transport for model calls, server-sent events (SSE) and multipart uploads. The handle is cloneable and implements `Send + Sync`. Its connection pool runs on the Compio thread where you built it.

## Try the local example

From the repository root or this crate, with Rust 1.97.1 or later, run the [loopback demo](examples/local_agent.rs). After Cargo fetches dependencies, no network service or API key is required.

```bash
cargo run --locked --example local_agent
```

## Pick a Rig interface

Use **one** of the following configurations in your application. When working with a sibling checkout, replace the `git` and `branch` keys with `path = "../huacaya/crates/rig-cyper"`.

`rig-cyper` uses Cyper’s Git `master` branch. Commit your application’s `Cargo.lock` to keep a known revision of each Git dependency. Hosts on Compio 0.19 should update their runtime dependency as shown below. A separate Compio runtime version can leave the adapter unable to find the host runtime.

### Rig 0.47.2

```toml
[dependencies]
compio = { version = "=0.20.0-beta.2", features = ["macros", "time", "polling"] }
rig = { version = "=0.47.2", default-features = false, features = ["agent"] }
rig-cyper = { git = "https://github.com/alpaca-herd/huacaya.git", branch = "main" }
```

The default `rig-047` feature implements `send`, `send_streaming` and `send_multipart`. Ordinary responses and multipart responses expose lazy bodies. Non-2xx errors retain the status, headers and up to 64 KiB of diagnostic bytes.

### Rig 0.48.0-rc.5

```toml
[dependencies]
compio = { version = "=0.20.0-beta.2", features = ["macros", "time", "polling"] }
rig = { version = "=0.48.0-rc.5", default-features = false, features = ["agent"] }
rig-cyper = { git = "https://github.com/alpaca-herd/huacaya.git", branch = "main", default-features = false, features = ["rig-048"] }
```

The `rig-048` feature implements a single `send` method. All HTTP status codes reach Rig in a `Response<ResponseBody>`. Callers of the low-level interface can use Rig's `reject_non_success` to apply a status policy. Both adapter features can coexist in one build.

## Connect a provider

Set `OPENAI_API_KEY` and `OPENAI_MODEL` in the environment. Use `OPENAI_BASE_URL` for a trusted compatible endpoint. Running this example submits a prompt and can incur provider charges.

```rust
use rig::{AgentBuilder, providers::openai::OpenAIConfig};
use rig_cyper::CyperClient;

#[compio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let http = CyperClient::new()?;
    let provider = OpenAIConfig::from_env()?.connect(http);
    let chat = provider.chat(std::env::var("OPENAI_MODEL")?);
    let agent = AgentBuilder::new(chat).build();

    let reply = agent.prompt("What is server-sent event streaming?").await?;
    println!("{}", reply.output());
    Ok(())
}
```

For an incremental response, see the [streaming example](examples/chat.rs). It polls text events and calls `finish()` to surface a late failure.

```bash
cargo run --locked --example chat -- 'Explain HTTP streaming in one sentence.'
```

## Configure a shared client

```rust
use std::{num::NonZeroUsize, time::Duration};
use rig_cyper::CyperClient;

#[compio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = CyperClient::builder()
        .max_in_flight(NonZeroUsize::new(8).unwrap())
        .queue_capacity(NonZeroUsize::new(16).unwrap())
        .io_timeout(Duration::from_secs(30))
        .pool_idle_timeout(Duration::from_secs(60))
        .pool_max_idle_per_host(4)
        .configure(|c| c.no_proxy())
        .build()?;
    let _other = client.clone();
    Ok(())
}
```

| Setting | Default | Effect |
| --- | --- | --- |
| `max_in_flight` | 64 | A live response body retains a slot. Finish or drop held bodies before waiting for another slot. |
| `queue_capacity` | 64 | Once the queue fills, further submissions wait asynchronously. |
| `io_timeout` | Off | Limits the wait for response headers and each requested chunk separately. Queue time and pauses between reads are excluded. |
| `pool_idle_timeout` | 90 s | Expire idle HTTP/1.1 and HTTP/2 connections. `None` disables expiration and retains reuse. A zero duration skips periodic scans but still allows expiration on checkout. |
| `pool_max_idle_per_host` | Unlimited | Limit idle connections per scheme, host and port. `0` disables pooling. `max_in_flight` controls active requests. |
| `configure` | System proxy settings | Customize Cyper before startup. The example turns proxies off. |

Clones share one pool. The owner runtime scans periodically, so an expired connection can close later than the idle threshold. An idle timeout does not set a deadline for an active response. Calling `configure` and the pool setters in sequence applies them in call order.

For a total deadline, wrap the whole operation in `compio::time::timeout`, including body consumption. Avoid logging request headers or error bodies that could contain credentials or user input.

## Lifetime and cancellation

- Build inside a running Compio runtime. Otherwise construction returns `BuildError::NoRuntime`. Keep that runtime moving while other threads use the handle. Destroying it wakes queued requests with an error. Pausing it can leave them waiting.
- Drop the in-progress future or response stream to cancel. Keeping the stream alive without polling pauses consumption. A provider may continue processing work already accepted.
- Successful ordinary responses collect the entire body when awaited. Rig encodes multipart requests in memory. Prefer streaming for large responses.
- HTTPS uses Rustls with platform certificate verification and negotiates HTTP/2 or HTTP/1.1. Automatic redirects stay disabled to protect provider headers. Configure the final endpoint directly.
- HTTP/3, WebSockets, browser WASM and thread-local tool scheduling are outside this adapter's scope.

The adapter starts no Tokio runtime. Hyper brings transitive Tokio dependencies. Other packages can re-enable Rig's default Reqwest transport through Cargo feature unification. Inspect the application dependency graph with `cargo tree -e features` if you see unexpected behavior.

[MIT license](LICENSE) · Copyright © 2026 Alpaca Herd
