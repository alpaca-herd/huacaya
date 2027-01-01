# 致谢

[English](ACKNOWLEDGEMENTS.md) · [简体中文](ACKNOWLEDGEMENTS_zh.md) · [Huacaya](README_zh.md)

感谢 Rust 异步编程与智能体社区，尤其感谢以下项目的作者、维护者和贡献者。

| 项目 | Huacaya 如何使用 |
| --- | --- |
| [Rig](https://github.com/0xPlaygrounds/rig) · [MIT](https://github.com/0xPlaygrounds/rig/blob/v0.47.2/LICENSE) | Playgrounds 团队与 Rig 贡献者提供了模型接口、提供方协议、Agent 循环和 SSE 解码器。`rig-http` 的接口设计让应用可以自行选择传输层。 |
| [Cyper](https://github.com/compio-rs/cyper) · [MIT](https://github.com/compio-rs/cyper/blob/a17af9e983dab5676f63556d525411d10757f58f/LICENSE) | Berrysoft 和 Cyper 贡献者提供了 `rig-cyper` 所依赖的 HTTP 客户端、连接池和响应字节流。 |
| [Compio](https://github.com/compio-rs/compio) · [MIT](https://github.com/compio-rs/compio/blob/v0.20.0-beta.2/LICENSE) | Berrysoft 和 Compio 贡献者提供执行器、网络 I/O 与计时器，使模型请求能够复用应用的运行时。 |

## 传输与并发

- [Hyper](https://github.com/hyperium/hyper)、[hyper-util](https://github.com/hyperium/hyper-util)、[h2](https://github.com/hyperium/h2)、[http](https://github.com/hyperium/http) 和 [Bytes](https://github.com/tokio-rs/bytes) 提供 HTTP 实现、协议类型和字节缓冲区。
- [async-channel](https://github.com/smol-rs/async-channel) 与 [futures-rs](https://github.com/rust-lang/futures-rs) 提供有界队列、取消信号和流适配工具。
- [Rustls](https://github.com/rustls/rustls)、[rustls-platform-verifier](https://github.com/rustls/rustls-platform-verifier) 和 [AWS-LC for Rust](https://github.com/aws/aws-lc-rs) 支持默认 HTTPS 配置。

## 测试与测量

- 感谢 [Rig 提供的录制响应](https://github.com/0xPlaygrounds/rig/tree/v0.47.2/crates/rig-cassette/fixtures/cassettes)，让我们可以回放 OpenAI、Anthropic 和 Gemini 的文本与并行工具调用。[可选回放测试](crates/rig-cyper/tests/recorded.rs)从独立检出的 Rig 仓库读取六份样本，Huacaya 仓库不分发这些录制文件。
- [Tokio](https://github.com/tokio-rs/tokio)、[Reqwest](https://github.com/seanmonstar/reqwest) 和 [rig-reqwest](https://github.com/0xPlaygrounds/rig/tree/v0.47.2/crates/rig-reqwest) 为[性能对照客户端](bench/src/bin/reqwest.rs)提供支持。适配器使用的部分底层库也依赖 Tokio。
- [可选本地推理测试](scripts/local_model.py)通过 [PyTorch](https://github.com/pytorch/pytorch) 和 [Transformers](https://github.com/huggingface/transformers) 加载已有的 [GPT-2](https://huggingface.co/openai-community/gpt2) 快照，借助 [Hypercorn](https://github.com/pgjones/hypercorn) 与 [hyper-h2](https://github.com/python-hyper/h2) 提供回环服务。仓库不包含模型权重。

## 归属与许可

Huacaya 由 Alpaca Herd 独立维护。项目代码和文档采用 [MIT 许可证](LICENSE)。第三方软件、模型权重和录制响应各自保留原有许可及使用条款。[工作区锁文件](Cargo.lock)记录 Rust 依赖的解析版本，包含开发工具。可运行 `cargo tree --locked -p rig-cyper -e normal` 查看默认库的常规依赖。
