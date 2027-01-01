# 参与 Huacaya

[English](CONTRIBUTING.md) · [简体中文](CONTRIBUTING_zh.md) · [项目首页](README_zh.md)

排查传输问题时，最有帮助的是可复现的最小用例。[本地 Agent 示例](crates/rig-cyper/examples/local_agent.rs)和 [HTTP 测试](crates/rig-cyper/tests/http/)都不需要提供方账号。

## 准备开发环境

使用 Rust 1.97.1 或更新版本，安装 `rustfmt` 和 Clippy。Linux 验证还使用 Bash、Python 3.12 或以上、C 构建工具链、OpenSSL 命令行及开发文件、`pkg-config`。基准测试读取 `/proc/self/status`。本地验证无需云端 API 密钥。

```bash
git clone https://github.com/alpaca-herd/huacaya.git
cd huacaya
cargo run --locked --example local_agent
```

默认成员是 [rig-cyper](crates/rig-cyper/)。共享传输逻辑在 `src/transport.rs`，两版 Rig 的状态处理和正文转换分别在 `src/v047.rs`、`src/v048.rs`。[探针](probes/)和[基准](bench/)只用于开发，修改时请保持其可选依赖与默认适配器隔离。

[本地工具库](crates/rig-compio-tools/README_zh.md)的排队和取消逻辑在 `src/dispatch.rs`。两版 Rig 接口共同引入 `src/tool.rs`。请分别启用两版功能运行[文章读取测试](examples/read-link/README_zh.md)。工作区的全部功能测试也会运行两个示例程序的测试。

## 更新 Cyper

[工作区清单](Cargo.toml)跟踪 Cyper 的 `master` 分支。`--locked` 使用已提交的 [Cargo.lock](Cargo.lock)。需要升级时，从根目录执行以下命令。

```bash
cargo update -p cyper
git diff -- Cargo.lock
/bin/bash scripts/verify.sh --full
```

确认 `cyper` 和 `cyper-core` 来自同一 Git 提交，整个工作区使用同一版 Compio。若同步更新可选的源码对照，请在相邻仓库检出对应提交，并检查 `probes/upstream/Cargo.lock`。同版本号的注册表包可能缺少上游连接池改动。Cargo 打包会移除 Git 来源，因此 `rig-cyper` 暂时通过 Git 或路径分发。`rig-compio-tools` 可独立打包。

## 根据改动选择检查项

```bash
cargo fmt --all --check
rustfmt --edition 2024 --check crates/rig-compio-tools/src/tool.rs
cargo test --locked
cargo test --locked -p rig-cyper --no-default-features --features rig-048
cargo test --locked --workspace --all-features
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p rig-cyper --all-features --no-deps
```

前两条测试命令分别验证两套 Rig 接口。工作区测试检查 Cargo 功能合并后的行为。修改跨线程传递逻辑时，建议额外测试启用和关闭 `sync` 的 [Cyper 契约探针](probes/README.md)。

```bash
/bin/bash scripts/verify.sh
/bin/bash scripts/verify.sh --full
```

常规[验证脚本](scripts/verify.sh)还会检查依赖来源、TLS 证书拒绝、示例运行和短超时回收。`--full` 增加优化构建、混合并发、默认空闲超时测试（最多等待 210 秒）和独立解包测试。在 Git 工作区内，脚本用 `tar` 导出受跟踪源码，保留根锁文件，并单独验证工具库的 `.crate` 包。脚本不会发布软件包。

- [可选源码对照](docs/verification.md#复查源码与诊断)需要在仓库旁边检出三个固定提交。回放录制响应时读取 Rig 的 `v0.47.2` 标签。普通改动可以直接运行常规测试。
- [本地 HTTPS 和推理测试](docs/verification.md#本地模型验证)通过环境变量启用，再执行 `--full`。提交内容请排除模型权重、凭据和真实对话。
- 性能相关改动可单独运行[回环基准](bench/README_zh.md)，避免同时进行编译。报告请注明驱动、样本量、延迟分布和取消结果。

## 报告问题和提交改动

提交 [Issue](https://github.com/alpaca-herd/huacaya/issues) 时，请附操作系统、`rustc -Vv` 输出、Rig 和 Cyper 版本、启用的功能、Compio 驱动及最小复现。说明问题出现在收到响应头前、读取正文时还是取消之后。请移除 API 密钥、私有地址和请求数据。

向 `main` 提交拉取请求时，请概述行为变化、已执行的检查及尚未覆盖的情况。修复缺陷时尽量补充回归测试，修改公开接口时同步更新中英文指南。本项目采用 [MIT 许可证](LICENSE)。
