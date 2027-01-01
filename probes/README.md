# Cyper contract probes

[Huacaya](../README.md) · [中文验证记录](../docs/verification.md)

The [probes](src/lib.rs) check how unmodified Cyper types fit Rig's native HTTP interfaces. The standard probes share the workspace’s locked Cyper Git revision. Run the following commands from the Huacaya root.

```bash
cargo test --locked -p cyper-contract-probes
cargo test --locked -p cyper-contract-probes --features sync
cargo test --locked -p cyper-contract-probes --features rc --bin rc
cargo test --locked -p cyper-contract-probes --features rc,sync --bin rc
```

| Check | Expected behavior |
| --- | --- |
| Default | Cyper's client and send futures fail the native thread bounds. The two negative doctests pass when compilation rejects them. |
| `sync` | The raw request passes type checks, but polling it on a foreign Compio thread triggers a specific `SendWrapper` panic. The test checks the panic from the worker. |
| Both configurations | A live response byte stream can move to another runtime, yield data and be dropped there. |
| `rc` | The [Rig 0.48.0-rc.5 example](src/bin/rc.rs) exercises a normal response, fragmented SSE and a real tool invocation on a loopback server. |

With `--nocapture`, the expected compiler diagnostics and thread panic can appear in the output. Check the test result. Run the two default and `sync` probes separately because a workspace-wide all-features run enables `sync`.

## Optional source comparison

The [nested workspace](upstream/Cargo.toml) resolves three adjacent source checkouts. Its own lockfile and patches leave the main workspace independent. Follow the [checkout instructions](../docs/README.md#upstream-checkouts) before running it.

```bash
cargo test --locked --manifest-path probes/upstream/Cargo.toml
cargo test --locked --manifest-path probes/upstream/Cargo.toml --features sync
```

## 中文说明

常规探针使用工作区锁定的 Cyper Git 提交。在工作区根目录分别执行上面四条常规命令。默认配置用两个预期编译失败的例子验证请求 Future 的线程约束。启用 `sync` 后，原始请求虽然通过类型检查，换线程轮询仍会触发 `SendWrapper` 保护。测试会核对这个特定的 panic。两种配置都验证了响应字节流可跨运行时读取和丢弃。`rc` 额外验证 Rig 候选版与适配器的实际交互。

全工作区开启全部功能时会统一启用 `sync`，因此需要单独运行默认配置。只有可选的源码对照需要[检出三个上游仓库](../docs/verification.md#复查源码与诊断)。
