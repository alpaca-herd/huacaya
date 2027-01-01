# 更新记录

[English](CHANGELOG.md) · [简体中文](CHANGELOG_zh.md) · [项目首页](README_zh.md)

## 尚未发布

### 新增

- [`rig-compio-tools`](crates/rig-compio-tools/README_zh.md) 在所属 Compio 线程执行 `!Send` 工具 Future。[ReadLink 示例](examples/read-link/README_zh.md)通过真实的回环 GET 验证取消、缓存归属和跨线程调用。
- [`rig-cyper` 适配器](crates/rig-cyper/README_zh.md)支持 Rig 0.47.2 和 0.48.0-rc.5。
- 共享连接池、有界并发与排队、逐块读取超时、取消和运行时退出处理。
- 基于 Rustls 的 HTTP/1.1 和 HTTP/2、流式正文、multipart 表单及分版本的错误处理。
- [本地 Agent](crates/rig-cyper/examples/local_agent.rs)、[流式命令行示例](crates/rig-cyper/examples/chat.rs)、[兼容性探针](probes/README.md)和[可复现的回环测量](bench/README_zh.md)。

### 变更

- 工作区改用 Cyper Git `master` 和 Compio `=0.20.0-beta.2`。请同步更新宿主运行时。[锁文件](Cargo.lock)将 Cyper 和 cyper-core 固定在同一提交。
- HTTP/1.1 与 HTTP/2 连接池可在[没有后续请求时主动回收](docs/verification.md#连接池及范围)过期连接。客户端构建器新增 `pool_idle_timeout` 和 `pool_max_idle_per_host`。

### 已知限制

`rig-cyper` 依赖上游 Git 提交期间，请通过 Git 或本地路径接入。当前传输层不支持自动重定向、HTTP/3 和 WebSocket。
