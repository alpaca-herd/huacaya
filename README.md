<h1 align="center">Huacaya</h1>

<p align="center">
  <a href="README.md">English</a> · <a href="README_zh.md">简体中文</a>
</p>

<p align="center">Rust components for building AI agents on Compio.</p>

[**rig-cyper**](crates/rig-cyper/) lets a [Rig](https://github.com/0xPlaygrounds/rig) agent use the [Compio](https://github.com/compio-rs/compio) runtime your application already runs. [Cyper](https://github.com/compio-rs/cyper) handles HTTP. Rig keeps its provider APIs, streaming decoders and tool calls.

[**rig-compio-tools**](crates/rig-compio-tools/) lets a tool keep `Rc<RefCell<AppState>>` across an asynchronous operation. A small proxy implements Rig’s native `Tool` interface while Compio runs the tool on its owner thread. Each library can be used independently.

## Try it without an API key

Use Rust 1.97.1 or later. Cargo fetches dependencies on the first build. The example itself talks only to a loopback server.

```bash
git clone https://github.com/alpaca-herd/huacaya.git
cd huacaya
cargo run --locked --example local_agent
```

The [example](crates/rig-cyper/examples/local_agent.rs) checks an ordinary response, reads text split across server-sent events and executes an addition tool. The server checks the tool call ID and the result before returning `17 + 25 = 42`. The last line reports the Compio driver and checks that no Tokio runtime is active on the current thread.

## Use a thread-local tool

From a checkout with both crates, run the [article reader](examples/read-link/README.md).

```bash
cargo run --locked -p huacaya-read-link
```

The model endpoint asks for article 0. While its real HTTP GET is pending, the app borrows the same state mutably and selects article 1. The tool then caches the body under ID 0 and returns it to Rig. Both HTTP servers use loopback. The model reply is scripted.

Implement [`LocalTool`](crates/rig-compio-tools/src/tool.rs), build `ToolProxy::new(reader)?` inside Compio and register it with `.tool(proxy)`. The [tool guide](crates/rig-compio-tools/README.md) covers limits, cancellation and both Rig versions.

## Add it to a Rig application

Use the Git dependency below for the workspace's default crate. Disable Rig's default features so the application chooses its HTTP client. Use the same Compio version as the adapter so they share a runtime. Cargo resolves both Huacaya `main` and Cyper `master` in your application. Commit your own `Cargo.lock` to reproduce those revisions.

```toml
[dependencies]
compio = { version = "=0.20.0-beta.2", features = ["macros", "time", "polling"] }
rig = { version = "=0.47.2", default-features = false, features = ["agent"] }
rig-cyper = { git = "https://github.com/alpaca-herd/huacaya.git", branch = "main" }
```

Create the client **inside the runtime that will drive network I/O**. This example reads `OPENAI_API_KEY`, `OPENAI_MODEL` and an optional `OPENAI_BASE_URL`. Running it sends a prompt to that endpoint and may incur charges.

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

| Rig version | `rig-cyper` feature | HTTP interface |
| --- | --- | --- |
| `0.47.2` | `rig-047` (default) | Separate ordinary, streaming and multipart requests |
| `0.48.0-rc.5` | `rig-048`, with default features disabled | Unified request and response bodies |

See the [crate guide](crates/rig-cyper/README.md) for both dependency sets, limits, timeouts and cancellation. The [streaming CLI](crates/rig-cyper/examples/chat.rs) and [release candidate example](probes/src/bin/rc.rs) show both interfaces.

## How the transport works

Cyper's client and connector stay on their owning Compio thread. Rig receives a cloneable `Send + Sync` handle. A bounded queue forwards requests to a local task, and callers can read the response stream from another thread. Keep the owner runtime running until outstanding work finishes.

- Drop a pending request or response stream to signal cancellation. A live body holds a slot until it ends or is dropped.
- HTTPS uses Rustls with platform certificate verification. Redirects are disabled. Use the provider’s final URL.
- Cyper’s [idle pool timer](docs/README.md#idle-connections) runs on Compio even between requests. Set `pool_idle_timeout` and `pool_max_idle_per_host` on the builder to tune reuse. Hyper depends on Tokio types. The adapter starts no Tokio runtime.

## Explore the workspace

| Path | Purpose |
| --- | --- |
| [`crates/rig-cyper`](crates/rig-cyper/) | The library selected by `cargo build` and `cargo test` at the root |
| [`crates/rig-compio-tools`](crates/rig-compio-tools/) | Typed tool proxies and a bounded Compio-local worker |
| [`examples/read-link`](examples/read-link/) | Single-threaded agent demo and cross-thread regression tests |
| [`probes`](probes/) | Compile-time and runtime checks for Cyper and both Rig versions |
| [`bench`](bench/README.md) | Isolated Compio and Tokio clients with loopback measurements |
| [`docs`](docs/README.md) | Test results, coverage and reproduction instructions |

Run `cargo test --locked --workspace --all-features` for all five members. The optional [source comparison](probes/upstream/Cargo.toml) uses its own lockfile and adjacent upstream checkouts. Normal builds do not need those checkouts.

[Contributing](CONTRIBUTING.md) · [Changes](CHANGELOG.md) · [Acknowledgements](ACKNOWLEDGEMENTS.md) · [MIT license](LICENSE)

Copyright © 2026 Alpaca Herd.
