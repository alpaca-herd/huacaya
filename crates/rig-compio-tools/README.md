# rig-compio-tools

[English](README.md) · [简体中文](README_zh.md)

Run a typed Rig tool that owns `Rc<RefCell<T>>` and keeps it across an `.await`. The host keeps its existing Compio runtime. Rig's normal agent loop sees a cloneable `ToolProxy<T>` implementing its native `Tool + Send + Sync` contract.

## Try a full agent locally

From the Huacaya workspace, run either version of the `examples/read-link` application. No key or external website is needed.

```bash
cargo run --locked -p huacaya-read-link
cargo run --locked -p huacaya-read-link --no-default-features --features rig-048 --bin read-link-rc
```

The example uses two loopback HTTP endpoints. A scripted model calls `read_link` with an article ID. While the GET is pending the application mutably borrows the same state and selects another article. Only then does the server send the body. The tool writes the response to the original entry, and the model endpoint checks both the tool call ID and the returned text.

## Write a tool

For an application next to a local `huacaya/` checkout, start with the following dependencies. This example reads the host application's manifest using Compio. It invokes the proxy directly, without an HTTP transport.

```toml
[dependencies]
compio = { version = "=0.20.0-beta.2", features = ["macros", "time", "polling", "fs"] }
rig = { version = "=0.47.2", default-features = false, features = ["agent"] }
rig-compio-tools = { path = "../huacaya/crates/rig-compio-tools" }
serde_json = "1"
```

```rust
use std::{cell::RefCell, path::PathBuf, rc::Rc};
use rig::tool::Tool;
use rig_compio_tools::v047::{LocalTool, ToolContext, ToolExecutionError, ToolProxy};
use serde_json::{Value, json};

struct State {
    path: PathBuf,
    cache: Option<String>,
}

struct ReadNote(Rc<RefCell<State>>);

impl LocalTool for ReadNote {
    const NAME: &'static str = "read_note";
    type Args = Value;
    type Output = String;

    fn description(&self) -> String { "Read the selected note".into() }
    fn parameters(&self) -> Value {
        json!({"type":"object", "properties":{}, "additionalProperties":false})
    }

    async fn call(&self, _: &mut ToolContext, _: Value) -> Result<String, ToolExecutionError> {
        let state = self.0.clone();
        let path = state.borrow().path.clone();
        let bytes = compio::fs::read(&path).await.map_err(ToolExecutionError::from_error)?;
        let text = String::from_utf8(bytes).map_err(ToolExecutionError::from_error)?;
        let mut app = state.borrow_mut();
        if app.path != path {
            return Err(ToolExecutionError::cancelled("note changed"));
        }
        app.cache = Some(text.clone());
        Ok(text)
    }
}

#[compio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let state = Rc::new(RefCell::new(State {
        path: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
        cache: None,
    }));
    let proxy = ToolProxy::new(ReadNote(state.clone()))?;
    let text = proxy.call(&mut ToolContext::new(), json!({})).await?;
    assert_eq!(state.borrow().cache.as_ref(), Some(&text));
    Ok(())
}
```

For an agent, register the proxy with `AgentBuilder::new(chat).tool(proxy).build()`. Use `agent.prompt(prompt).max_turns(2).await` to allow the model to call a tool and receive its result. Select a matching version in your application.

| Rig | Adapter features | Imports |
| --- | --- | --- |
| `=0.47.2` | Default `rig-047` | `rig_compio_tools::v047` |
| `=0.48.0-rc.5` | `default-features = false, features = ["rig-048"]` | `rig_compio_tools::v048` |

Both interfaces can coexist. If you use `rig-cyper`, select the same interface there. The tool crate itself depends on the Rig core contracts and Compio, and leaves the model's HTTP backend to the host.

## Execution contract

- Construct the proxy inside the running owner runtime. Registration snapshots the name, description, parameters and annotations. The tool is owned for the worker’s lifetime and must be `'static`. Its calls may borrow `&self` and `&mut ToolContext` across suspension.
- The owner receives typed arguments and a per-call context. Args must be owned, deserializable, `Send + Sync`. Outputs must be owned, `Send` and implement Rig's `IntoToolOutput`. Return a `ToolExecutionError` with model-safe feedback. Typed result metadata is returned even on an error. Changes to inbound context slots stay local to that invocation.
- `ToolProxy::new` runs one call at a time and admits 32 queued calls per tool. Later submissions wait asynchronously. Use `ToolProxy::with_limits` with `Limits` and nonzero capacities to allow interleaving. Avoid recursively waiting for a slot on an already saturated tool.
- Release every `Ref` and `RefMut` before awaiting. Other tasks can run on the same thread while yours is pending. Recheck that the target is still current before writing to a cache.
- Dropping the caller's future signals cancellation. A cancelled queued call is skipped when dequeued. A pending local future is dropped when the worker observes cancellation. Completed effects cannot be undone. For a deadline including queue time, wrap the call in `compio::time::timeout` on a Compio runtime.
- `close()` stops new submissions on every clone and drains admitted work. Dropping the last handle lets the worker exit. If the owner runtime is destroyed, outstanding calls receive `Cancelled` with code `local_tool_closed`. Pausing the owner can leave callers waiting. The worker starts no OS thread or extra runtime.

[MIT license](LICENSE) · Copyright © 2026 Alpaca Herd
