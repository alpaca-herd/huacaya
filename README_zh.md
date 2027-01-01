<h1 align="center">Huacaya</h1>

<p align="center">
  <a href="README.md">English</a> · <a href="README_zh.md">简体中文</a>
</p>

<p align="center">面向 Compio 应用的 Rust 智能体组件。</p>

通过 [**rig-cyper**](crates/rig-cyper/README_zh.md)，[Rig](https://github.com/0xPlaygrounds/rig) 智能体可以复用应用已有的 [Compio](https://github.com/compio-rs/compio) 运行时。[Cyper](https://github.com/compio-rs/cyper) 负责 HTTP 请求，模型提供方接口、流式解码和工具调用仍由 Rig 处理。

通过 [**rig-compio-tools**](crates/rig-compio-tools/README_zh.md)，工具可以在异步操作前后访问同一份 `Rc<RefCell<AppState>>`。代理实现 Rig 原生 `Tool` 接口，Compio 在所属线程上执行工具。两个库可以独立使用。

## 无需 API 密钥，先在本机运行

使用 Rust 1.97.1 或更高版本。首次构建时 Cargo 需要获取依赖，示例运行期间只访问本机回环地址。

```bash
git clone https://github.com/alpaca-herd/huacaya.git
cd huacaya
cargo run --locked --example local_agent
```

[示例](crates/rig-cyper/examples/local_agent.rs)先验证普通响应和分段的 SSE 文本，再实际调用加法工具。模拟服务核对工具调用 ID 和计算结果后，才会返回 `17 + 25 = 42`。最后一行显示 Compio 使用的驱动，并检查当前线程没有运行 Tokio。

## 使用线程本地工具

从包含两个 crate 的工作区根目录启动[文章读取示例](examples/read-link/README_zh.md)。

```bash
cargo run --locked -p huacaya-read-link
```

模型端请求文章 0。在真实的 HTTP GET 等待响应期间，应用对同一份状态取得可变借用并切换到文章 1。工具随后把正文写入文章 0 的缓存，并将它返回给 Rig。两个 HTTP 端点都在本机，模型回复由脚本提供。

为工具实现 [`LocalTool`](crates/rig-compio-tools/src/tool.rs)，在 Compio 内通过 `ToolProxy::new(reader)?` 构建代理，再用 `.tool(proxy)` 注册。[工具指南](crates/rig-compio-tools/README_zh.md)介绍并发限制、取消行为和两版 Rig 的接入方式。

## 在 Rig 应用中接入

在宿主的 `Cargo.toml` 加入以下依赖。关闭 Rig 默认功能，由应用指定 HTTP 客户端。宿主与适配器应使用同一版本的 Compio，以共享运行时。Cargo 会在宿主项目中解析 Huacaya `main` 和 Cyper `master`。请提交宿主的 `Cargo.lock` 以固定这两个 Git 提交。

```toml
[dependencies]
compio = { version = "=0.20.0-beta.2", features = ["macros", "time", "polling"] }
rig = { version = "=0.47.2", default-features = false, features = ["agent"] }
rig-cyper = { git = "https://github.com/alpaca-herd/huacaya.git", branch = "main" }
```

**在负责网络 I/O 的 Compio 运行时内创建客户端。** 下面的示例读取 `OPENAI_API_KEY`、`OPENAI_MODEL` 和可选的 `OPENAI_BASE_URL`。运行后会向该服务发送提示词，可能产生费用。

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

| Rig 版本 | `rig-cyper` 功能 | HTTP 接口 |
| --- | --- | --- |
| `0.47.2` | 默认启用 `rig-047` | 普通、流式、表单请求分别调用 |
| `0.48.0-rc.5` | 关闭默认功能，启用 `rig-048` | 统一请求体和响应体 |

两套依赖配置、并发限制、超时和取消行为见 [crate 指南](crates/rig-cyper/README_zh.md)。还可以查看[流式命令行示例](crates/rig-cyper/examples/chat.rs)和[候选版示例](probes/src/bin/rc.rs)。

## 传输层如何工作

Cyper 客户端及连接器留在创建它们的 Compio 线程。Rig 持有可克隆的 `Send + Sync` 句柄，通过有界队列向本地任务提交请求。调用方可以跨线程读取响应流。宿主应持续驱动原运行时，直到请求完成或取消。

- 丢弃等待中的请求或响应流会发出取消信号。持有尚未读完的正文仍会占用并发名额。
- HTTPS 使用 Rustls 和平台证书校验。自动重定向已关闭，请直接配置服务的最终地址。
- Cyper 的[连接池计时器](docs/verification.md#连接池及范围)由 Compio 驱动，停止发出新请求后仍会回收过期连接。可通过 `pool_idle_timeout` 和 `pool_max_idle_per_host` 调整复用策略。Hyper 间接依赖 Tokio，适配器无需额外启动 Tokio 运行时。

## 工作区结构

| 路径 | 用途 |
| --- | --- |
| [`crates/rig-cyper`](crates/rig-cyper/) | 在根目录运行 `cargo build` 和 `cargo test` 时默认选中的库 |
| [`crates/rig-compio-tools`](crates/rig-compio-tools/README_zh.md) | 类型化工具代理和有界的 Compio 本地任务 |
| [`examples/read-link`](examples/read-link/README_zh.md) | 单线程 Agent 示例和跨线程回归测试 |
| [`probes`](probes/) | 检查 Cyper 的编译期和运行时约束，验证两版 Rig |
| [`bench`](bench/README_zh.md) | 分别构建 Compio 和 Tokio 客户端，测量本机回环表现 |
| [`docs`](docs/verification.md) | 线程约束、实测数据和复现步骤 |

执行 `cargo test --locked --workspace --all-features` 可检查全部五个成员。[源码对照](probes/upstream/Cargo.toml)使用独立锁文件和相邻的上游仓库，普通构建无需额外克隆这些仓库。

[参与贡献](CONTRIBUTING_zh.md) · [更新记录](CHANGELOG_zh.md) · [致谢](ACKNOWLEDGEMENTS_zh.md) · [MIT 许可证](LICENSE)

版权所有 © 2026 Alpaca Herd。
