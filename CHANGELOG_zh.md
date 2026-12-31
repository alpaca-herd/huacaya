# 更新记录

[English](CHANGELOG.md) · [简体中文](CHANGELOG_zh.md) · [项目首页](README_zh.md)

## 尚未发布

### 新增

- [`rig-cyper` 适配器](crates/rig-cyper/README_zh.md)支持 Rig 0.47.2 和 0.48.0-rc.5，使用 Cyper 0.9.0 和 Compio 0.19.2。
- 共享连接池、有界并发与排队、逐块读取超时、取消和运行时退出处理。
- 基于 Rustls 的 HTTP/1.1 和 HTTP/2、流式正文、multipart 表单及分版本的错误处理。
- [本地 Agent](crates/rig-cyper/examples/local_agent.rs)、[流式命令行示例](crates/rig-cyper/examples/chat.rs)、[兼容性探针](probes/README.md)和[可复现的回环测量](bench/README_zh.md)。

### 已知限制

当前 Cyper 版本在取用连接时检查是否过期。[上游计时器改动](docs/verification.md#连接池及范围)已另行验证。当前传输层不支持自动重定向、HTTP/3 和 WebSocket。
