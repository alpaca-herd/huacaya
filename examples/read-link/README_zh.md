# 在同一条 Compio 线程上执行 ReadLink

[English](README.md) · [简体中文](README_zh.md) · [工具指南](../../crates/rig-compio-tools/README_zh.md)

从工作区根目录运行以下任一版本，无需模型密钥。

```bash
cargo run --locked -p huacaya-read-link
cargo run --locked -p huacaya-read-link --no-default-features --features rig-048 --bin read-link-rc
```

## 验证内容

[ReadLink](src/read_link.rs) 持有应用的 `Rc<RefCell<AppState>>`。宿主、工具任务、HTTP 客户端和两个回环端点都由同一个 Compio 运行时驱动。Rig 实际执行 Agent 循环，Chat Completions 端点按照脚本给出工具请求。文章正文通过另一条真实的 TCP 连接传输。两类请求共享 `CyperClient` 的连接池。

1. 模型端检查工具参数结构，用调用 ID `article-call` 请求 `read_link({"id":0})`。宿主从应用维护的文章列表里查找 URL，模型不能直接指定任意地址。
2. 工具克隆 `Rc`，借用状态复制 URL，释放借用，随后等待 GET。[HTTP 请求的 Future](src/main.rs) 满足 `Send`，包住它的工具 Future 是 `!Send`。
3. 文章服务收到 GET 后暂不发送响应。此时宿主对同一份状态取得可变借用，确认缓存仍为空，把选中文章改为 1。这个顺序由真实请求到达决定，无需用延时猜测工具是否已经挂起。
4. 工具恢复执行，核对当前线程和文章 URL，把正文写入 `cache[0]`。模型端检查 Rig 第二次请求中的工具调用 ID 和正文，验证无误后才返回最终回答。

正常完成的请求在切换选中项后仍会更新原文章。独立的取消用例会在正文尚未完整到达时丢弃 Agent 调用。服务端必须观察到 EOF 或连接复位，缓存必须保持为空，下一次请求必须成功。文章 URL 被替换、ID 越界和 503 同样不能写入缓存。

## 方案取舍

| 方案 | 适用情况 |
| --- | --- |
| 共享 `Arc<Mutex<T>>` | 状态自身满足 `Send`，且适合在多线程间共享。给已有的 `Rc` 再套锁仍无法跨线程移动。 |
| [`ToolProxy` 代理](../../crates/rig-compio-tools/src/tool.rs) | 应用保留线程本地状态，Rig 继续驱动 Agent。每次调用会增加有界队列、一次性回复通道和本地调度。 |
| 宿主自行驱动状态机 | 应用需要自定义模型或工具调度策略。本例可以直接复用 Rig 已有的 Agent 驱动。 |

代理处理跨线程边界。工具自身仍要在挂起前释放 `Ref` 或 `RefMut`。如果界面切换时需要取消生成，请丢弃旧调用，并按请求 ID 过滤已经送达的消息。取消需要运行时继续调度，无法撤销已完成的外部副作用。

## 复现

```bash
cargo test --locked -p rig-compio-tools -p huacaya-read-link --no-default-features --features rig-047
cargo test --locked -p rig-compio-tools -p huacaya-read-link --no-default-features --features rig-048
```

[具体类型检查](src/read_link/tests.rs)要求代理调用和 HTTP Future 满足 `Send`。针对本地 Future 的编译断言会在它意外变为 `Send` 时因类型歧义拒绝编译。[库文档测试](../../crates/rig-compio-tools/src/lib.rs)另行验证原生接口的两个编译失败场景。[调度测试](../../crates/rig-compio-tools/tests/worker.rs)覆盖排队、取消和运行时销毁。

[Linux 实测记录](../../docs/local-tools-linux.json)覆盖两个 Rig 版本、两种 Compio 驱动。每种组合以优化构建重复运行同一组 16 项非文档测试 25 轮。测试用例有重复，不代表覆盖了 1,600 种不同场景。未调用云端模型，也没有测量代理的性能开销。

如需在当前驱动上重复运行优化构建的非文档测试，可使用下面的循环。每次运行请核对输出的 `Compio` 驱动。

```bash
for feature in rig-047 rig-048; do
    for round in {1..25}; do
        cargo test --locked --release --tests -p rig-compio-tools -p huacaya-read-link \
            --no-default-features --features "$feature" -- --nocapture || exit 1
    done
done
```
