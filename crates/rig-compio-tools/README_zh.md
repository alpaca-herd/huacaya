# rig-compio-tools

[English](README.md) · [简体中文](README_zh.md)

让工具在 `.await` 前后访问同一份 `Rc<RefCell<T>>`。工具本体和 `!Send` Future 由宿主的 Compio 运行时持有。Rig 原生 Agent 循环接收可克隆的 `ToolProxy<T>`，它实现 `Tool`，满足 `Send + Sync`。

## 本地运行完整 Agent

在 Huacaya 工作区根目录运行 `examples/read-link` 的任一版本。示例无需密钥或外部网站。

```bash
cargo run --locked -p huacaya-read-link
cargo run --locked -p huacaya-read-link --no-default-features --features rig-048 --bin read-link-rc
```

示例启动两个本机 HTTP 端点。模拟模型通过文章 ID 调用 `read_link`。当 GET 请求已到达、服务端尚未发送正文时，应用对同一份状态取得可变借用并切换文章。随后服务器才返回正文。工具写回原文章的缓存，模型端核对工具调用 ID 和正文后返回最终回答。

## 编写工具

假设应用与本地 `huacaya/` 仓库相邻。下例通过 Compio 读取宿主的 Cargo 清单，直接调用代理，不需要 HTTP 传输层。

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

接入 Agent 时，用 `AgentBuilder::new(chat).tool(proxy).build()` 注册代理。调用 `agent.prompt(prompt).max_turns(2).await` 留出两轮模型交互，模型才能先请求工具，再接收工具结果。

| Rig 版本 | 适配器功能 | 导入路径 |
| --- | --- | --- |
| `=0.47.2` | 默认 `rig-047` | `rig_compio_tools::v047` |
| `=0.48.0-rc.5` | `default-features = false, features = ["rig-048"]` | `rig_compio_tools::v048` |

两版接口可以同时编译。如果使用 `rig-cyper`，也要为它选择相同版本的接口。工具库本身依赖 Rig 核心接口和 Compio，模型 HTTP 后端由宿主选择。

## 执行约束

- 在正在运行的 Compio 线程上构建代理。注册时保存名称、描述、参数结构和注解。工作任务持有工具，工具需要满足 `'static`。每次调用可以在挂起期间借用 `&self` 和 `&mut ToolContext`。
- 参数和每次调用独立的上下文会进入队列。参数需拥有自身数据、可反序列化并满足 `Send + Sync`。返回值也需拥有自身数据、满足 `Send` 并实现 Rig 的 `IntoToolOutput`。错误通过 `ToolExecutionError` 返回，注意区分内部诊断和模型可见信息。执行失败时仍能传回已发布的结果元数据，对输入槽位的修改只影响本次调用。
- `ToolProxy::new` 默认每个工具串行执行，另有 32 个排队位置，更多请求会异步等待。可通过 `ToolProxy::with_limits` 和 `Limits` 的非零参数开启交错执行。避免递归等待已占满的同一工具，否则可能死锁。
- 每次挂起前都要释放 `Ref` 和 `RefMut`。本线程的其他任务在此期间可以修改状态，写缓存前请重新核对目标。
- 丢弃调用方 Future 会发出取消信号。已取消的排队调用在出队时跳过，执行中的 Future 在工作任务观察到取消时释放。已经发生的副作用不会回滚。在 Compio 运行时中可用 `compio::time::timeout` 包住整个调用，将排队时间计入截止时间。
- `close()` 使所有克隆停止接收新调用，已经接纳的调用可继续完成。最后一个句柄释放后，工作任务可以退出。销毁所属运行时会唤醒未完成的调用，返回 `Cancelled` 和错误码 `local_tool_closed`。暂停驱动运行时可能使调用方继续等待。工具代理不创建额外线程或运行时。

[MIT 许可证](LICENSE) · 版权所有 © 2026 Alpaca Herd。
