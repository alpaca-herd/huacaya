# rig-cyper

[English](README.md) · [简体中文](README_zh.md) · [Huacaya](https://github.com/alpaca-herd/huacaya)

在已有的 Compio 运行时上调用 Rig。原生平台的 HTTP 适配器 `CyperClient` 支持普通模型请求、服务器发送事件（SSE）和 multipart 上传。句柄可以克隆，满足 `Send + Sync`。连接池由创建客户端的 Compio 线程驱动。

## 在本机试用

使用 Rust 1.97.1 或更高版本，从仓库根目录或本 crate 目录启动[回环示例](examples/local_agent.rs)。Cargo 获取依赖后，示例无需外部服务或 API 密钥。

```bash
cargo run --locked --example local_agent
```

## 选择 Rig 接口

在宿主应用中选择下面一组依赖。若宿主项目旁已有 `huacaya/`，可以把 `git` 和 `branch` 两项替换成 `path = "../huacaya/crates/rig-cyper"`。

`rig-cyper` 使用 Cyper 的 Git `master` 分支。请提交宿主的 `Cargo.lock`，以固定每项 Git 依赖的实际提交。使用 Compio 0.19 的宿主也需要按下方示例升级。若同时引入两版 Compio，适配器可能找不到宿主的运行时。

### Rig 0.47.2

```toml
[dependencies]
compio = { version = "=0.20.0-beta.2", features = ["macros", "time", "polling"] }
rig = { version = "=0.47.2", default-features = false, features = ["agent"] }
rig-cyper = { git = "https://github.com/alpaca-herd/huacaya.git", branch = "main" }
```

默认功能 `rig-047` 实现 `send`、`send_streaming` 和 `send_multipart`。普通和表单请求返回延迟读取的正文。遇到非 2xx 状态时，错误会保留状态码、响应头和最多 64 KiB 的诊断字节。

### Rig 0.48.0-rc.5

```toml
[dependencies]
compio = { version = "=0.20.0-beta.2", features = ["macros", "time", "polling"] }
rig = { version = "=0.48.0-rc.5", default-features = false, features = ["agent"] }
rig-cyper = { git = "https://github.com/alpaca-herd/huacaya.git", branch = "main", default-features = false, features = ["rig-048"] }
```

`rig-048` 实现统一的 `send` 方法。包括 429 在内的全部 HTTP 状态都会通过 `Response<ResponseBody>` 交给 Rig。直接使用底层接口的调用方可以用 Rig 的 `reject_non_success` 处理非成功状态。两版适配器功能可以同时编译。

## 接入模型提供方

在环境中设置 `OPENAI_API_KEY` 和 `OPENAI_MODEL`。使用可信的兼容服务时，可另设 `OPENAI_BASE_URL`。运行下面的示例会向提供方发送提示词，可能产生费用。

```rust
use rig::{AgentBuilder, providers::openai::OpenAIConfig};
use rig_cyper::CyperClient;

#[compio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let http = CyperClient::new()?;
    let provider = OpenAIConfig::from_env()?.connect(http);
    let chat = provider.chat(std::env::var("OPENAI_MODEL")?);
    let agent = AgentBuilder::new(chat).build();

    let reply = agent.prompt("请解释服务端如何通过 SSE 流式返回文本。").await?;
    println!("{}", reply.output());
    Ok(())
}
```

[命令行示例](examples/chat.rs)逐条输出流式文本，并在结尾调用 `finish()` 检查流结束时可能发生的错误。

```bash
cargo run --locked --example chat -- '用一句话解释 HTTP 流式响应。'
```

## 配置共享客户端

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

| 参数 | 默认值 | 作用 |
| --- | --- | --- |
| `max_in_flight` | 64 | 未读完的正文会占用名额。达到上限时，先读完或丢弃已有正文，再等待其他请求。 |
| `queue_capacity` | 64 | 队列满后，后续提交会异步等待。 |
| `io_timeout` | 关闭 | 分别限制发送到收到响应头、每次等待下一块数据的时间。排队和消费者暂停的时间不计入。 |
| `pool_idle_timeout` | 90 秒 | 设置 HTTP/1.1 和 HTTP/2 空闲过期阈值。`None` 关闭过期并保留复用。零时长跳过周期扫描，取用时仍可能过期。 |
| `pool_max_idle_per_host` | 无上限 | 按协议、主机名和端口限制空闲连接数。`0` 关闭连接池。活跃请求数由 `max_in_flight` 控制。 |
| `configure` | 系统代理设置 | 在启动前配置 Cyper。上面的示例关闭了代理。 |

克隆的客户端共享同一连接池。所属运行时定期扫描，连接实际关闭时间可能晚于空闲阈值。空闲超时不限制活跃响应的读取时间。`configure` 和连接池设置按调用顺序生效。

如需总时限，可以在请求发送和正文读取的整个操作外使用 `compio::time::timeout`。记录日志时留意响应错误正文和请求头可能包含的用户输入或凭据。

## 生命周期和取消

- 在活动的 Compio 运行时内构建客户端。缺少运行时会返回 `BuildError::NoRuntime`。跨线程使用时仍需持续驱动原运行时。销毁运行时后排队请求会收到错误，仅暂停运行时可能使其继续等待。
- 丢弃等待中的 Future 或响应流即可取消。停止轮询但保留流只会暂停读取。远端可能继续处理已接受的请求。界面切换时，应用还应按请求 ID 过滤已进入消息队列的旧内容。
- 等待成功的普通响应时会把正文完整读入内存。Rig 也会在内存中一次性编码 multipart 表单。大响应优先使用流式接口。
- HTTPS 使用 Rustls 和平台证书校验，协商 HTTP/2 或 HTTP/1.1。为避免把提供方凭据转发到其他地址，适配器始终关闭自动重定向。请直接填写最终端点。
- 适配器目前不提供 HTTP/3、WebSocket、浏览器 WASM 或线程本地工具调度。

适配器无需额外启动 Tokio 运行时。Hyper 间接依赖 Tokio，其他包启用 Rig 默认功能时也可能通过 Cargo 功能合并重新引入 Reqwest。可以在宿主中运行 `cargo tree -e features` 检查依赖。

[MIT 许可证](LICENSE) · 版权所有 © 2026 Alpaca Herd。
