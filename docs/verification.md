# Huacaya · 本地工具与 HTTP 传输验证

[English summary](README.md) · [项目首页](../README_zh.md) · [工具数据](local-tools-linux.json) · [传输数据](verification-linux.json) · [本机性能对照](../bench/README_zh.md)

## Cyper Git 基线

2027 年 1 月 1 日，[工作区清单](../Cargo.toml)改为跟踪 Cyper 的 Git `master`。[Cargo.lock](../Cargo.lock)将 `cyper` 和 `cyper-core` 固定到同一提交 [`a17af9e`](https://github.com/compio-rs/cyper/commit/a17af9e983dab5676f63556d525411d10757f58f)。两个库与示例共享 crates.io 的 Compio `0.20.0-beta.2`。Rig 仍支持 0.47.2 和 0.48.0-rc.5。[升级步骤](../CONTRIBUTING_zh.md#更新-cyper)包含锁文件和分发说明。

在 Rust 1.100.0 下，Linux `Poll` 和 `IoUring` 分别通过 68 项工作区测试，各自 0 失败、0 跳过。两次都启用了全部功能并包含默认跳过的连接回收及两版录制响应回放。在最低支持版本 Rust 1.97.1 上，`Poll` 也通过全部 68 项。两版接口还在 Rust 1.97.1 的独立宿主中分别使用路径依赖和本地 Git `main` 依赖运行了连接池配置示例。独立工具示例无需引入 Cyper。所有模型请求均发往本机回环服务。

[本次结构化结果](cyper-master-linux.json)记录了锁文件摘要、依赖来源与各组测试。各组存在重叠，不能直接相加。

| 检查 | Cyper `a17af9e` 的结果 |
| --- | --- |
| 混合并发 | 两种驱动、两版 Rig、两种读取方式共 40,960 次请求。成功、取消、断流、503 各占四分之一。8 批测试进程的套接字数量在每批前后均为 0。 |
| 连接池与 HTTP/2 取消 | 在优化构建中，每个驱动重复 25 轮，每轮 5 项，合计 250 次执行全部通过。 |
| 回环 HTTPS | 4,800 次完整响应请求验证连接复用。另有 800 次提前结束的 SSE，服务端确认旧连接断开，后续 800 次 Agent 调用均成功。 |
| 离线 GPT-2 | 两种驱动、两版 Rig 使用 HTTP/1.1 和 HTTP/2 共完成 48 次推理，逐次匹配 8 个参考 token。 |
| 独立解包 | 保留 Git 依赖和锁文件的工作区源码包通过 36 项适配器常规检查，两个可选用例由完整套件覆盖。工具库的 `.crate` 解包通过 16 项测试。 |

## 线程本地工具

2027 年 1 月 1 日，在 Rig 0.47.2 和 0.48.0-rc.5 上分别验证了[文章读取工具](../examples/read-link/README_zh.md)。`rig-compio-tools` 在原生 `Tool` 边界提供代理，工具本体和 Future 由 Compio 本地任务持有。保留 Rig 的模型、工具注册和 Agent 循环，无需修改任何上游 crate。

| 检查 | 结果 |
| --- | --- |
| 工具和 Future 的独立约束 | [两个预期编译失败用例](../crates/rig-compio-tools/src/lib.rs)分别隔离工具本体不满足 `Send + Sync` 和仅 Future 不满足 `Send`。在临时副本中将真实 `ReadLink::call` 强制传给要求 `Send` 的函数，两版编译诊断都指出 `Rc<RefCell<AppState>>` 跨过了 `fetch(...).await`。 |
| 同一份本地状态 | [工具](../examples/read-link/src/read_link.rs)在等待网络前复制 URL 并释放借用。GET 已到达但尚未收到响应时，宿主对同一份状态取得可变借用，把选中项改为 1。结果仍然写入 `cache[0]`，两轮模型请求之间的工具调用 ID 保持一致。 |
| 跨线程与取消 | [端到端用例](../examples/read-link/src/read_link/tests.rs)在没有 Compio 上下文的另一线程构建并运行 Agent，工具仍在原线程执行。丢弃等待中的 Agent 调用后，服务端观察到连接终止，缓存无残留，下一次调用成功。 |
| 调度与上下文 | [调度测试](../crates/rig-compio-tools/tests/worker.rs)覆盖排队、取消、乱序完成和运行时销毁。[上下文测试](../crates/rig-compio-tools/tests/context.rs)核对输入槽、结果元数据和结构化拒绝信息，防止取消后读到上次结果。 |

迁移 Cyper 前，工作区在 Linux `Poll` 上包含默认跳过用例共 63 项通过。Rust 1.97.1 上分别启用两版接口，每版 19 项通过。详细的重复测试口径、驱动和锁文件见[本地工具结果](local-tools-linux.json)。模型端使用受控回复，未评估云端模型的工具选择能力。

## 历史传输验证

以下历史测量来自 [`73199da` 对应的基线](https://github.com/alpaca-herd/huacaya/commit/73199da50f41aa0c74889948378d864ce127f43f)。2026-12-31，Manjaro Linux x86_64，内核 `6.18.68-1-MANJARO`。主工具链为 Rust 和 Cargo 1.100.0，另用独立工具链验证了清单声明的 Rust 1.97.1。

**结论**　可以保留 Rig 的模型、流式解码器和 Agent。原生平台上，Cyper 的发送过程需要留在创建它的线程。响应字节流可以直接交给 Rig。`rig-cyper` 实现传输接口，不改动上游 crate，也没有另写 Agent Driver。

## 版本与来源

下表仅记录 2026 年 12 月 31 日的历史测量。该版本使用注册表发布的 crate，具体版本见[当时的锁文件](https://github.com/alpaca-herd/huacaya/blob/73199da50f41aa0c74889948378d864ce127f43f/Cargo.lock)。右栏是当时用于对照的固定快照。

| 仓库 | 主工程验证版本与提交 | `参考文件/` 默认分支快照 |
| --- | --- | --- |
| Rig | `v0.47.2` · `681638ff4d5d9dc84b115568947da9396a055a5c` | `main` · `55796a73bcc9c8de271827ce753844ae6910dfb5`，对应 `v0.48.0-rc.5` |
| Cyper | `v0.9.0` · `d92be2a26ed2df956f05c24423b2131c02aa9e9c` | `master` · `3d0b2cecfeeb6ea167407c2e75b3cfcb3b7d7d1a`，清单版本 `0.10.0-beta.1` |
| Compio | `v0.19.2` · `1ff9aedeaf69939459fa45aef664d0a7eec856a0` | `master` · `65622b6044715f2e1093ffeeea5353e539e880c2`，清单版本 `0.20.0-beta.2` |

[工作区探针](../probes/Cargo.toml)和[源码探针](../probes/upstream/Cargo.toml)共用[测试代码](../probes/src/lib.rs)。后者通过路径依赖和 `[patch.crates-io]` 使用三个本地仓库。升级后两组探针都使用 `a17af9e`，与历史快照的线程约束结论一致。[连接池行为](#连接池及范围)已改变。

## 逐项检查

Rig 的 `WasmCompatSend`、`WasmCompatSync` 在原生平台分别要求 `Send` 和 `Sync`。`HttpClientExt` 本身要求两者，擦除类型和提供方的 `connect` 还要求客户端 `'static`。响应体只需 `Send + 'static`。Rust 的 `Send` 检查与运行时的线程检查需要分别验证。

| 检查项 | Cyper 默认配置加 `stream,http2` | 再启用 `cyper/sync` | 适配结果 |
| --- | --- | --- | --- |
| 客户端 `Send + Sync` | 否，内部是 `Rc<ClientInner>` | 类型通过 | `CyperClient` 只共享有界请求通道，可克隆、擦除、跨线程使用 |
| `RequestBuilder::send()` | 不满足 `Send`，编译诊断 E0277 | 满足 `Send + 'static`，异线程首次轮询触发线程保护 | 在所属 Compio 任务内构造和轮询 |
| `Client::execute(&self, request)` | 非 `Send`，且借用客户端 | 用拥有客户端的 `async move` 可满足 `Send + 'static` | 对外 Future 只携带可移动的句柄、请求和回复通道 |
| `Response::bytes()` | 可映射并装箱为 `LazyBody` | 同左 | 0.47 普通响应延迟收集字节，单块避免复制 |
| `Response::bytes_stream()` | 可映射为 `BoxedStream` 和 `ResponseBody::stream` | 同左 | 直接交出字节流，或在需要 Compio 超时时按需读取 |
| `cyper::Error` | `Send + Sync` | 同左 | 保留底层错误来源，区分传输错误和 HTTP 状态 |

`sync` 探针在创建客户端的线程保留最后一个句柄，将已经构造的请求 Future 移到另一条拥有独立 Compio 运行时的线程。在 `cyper/src/connector.rs` 克隆连接器时，`SendWrapper` 检测到错误线程并 panic。测试检查该特定 panic 的内容，其他异常不能算通过。响应探针单独在另一条线程读取尚未发送完的 HTTP/1.1 正文，提前丢弃后服务端读到 EOF。这些测试仅覆盖指定版本和功能组合。

### Rig 的两套契约

- [0.47.2 实现](../crates/rig-cyper/src/v047.rs)的 `send`、`send_multipart` 返回 `Send + 'static` Future。`send_streaming` 仅需 `Send`，返回的流仍须 `Send + 'static`。三条路径统一拒绝非 2xx 状态，保留响应头、状态和最多 64 KiB 的诊断字节。实际超出才标记截断，读到部分内容后断流仍保留前缀，根据声明的字符集解码。
- [0.48.0-rc.5 实现](../crates/rig-cyper/src/v048.rs)统一使用 `Send + 'static` 的发送 Future，返回惰性的 `ResponseBody`。非 2xx 也交给调用方，`reject_non_success` 负责构造状态错误。两版都关闭自动重定向，满足候选版的 `NoRedirects`。
- [传输实现](../crates/rig-cyper/src/transport.rs)通过 `Runtime::try_current()` 获取宿主运行时，使用 `spawn` 启动一个本地任务。`for_each_concurrent` 限制并发。取消时优先检查回复通道，已丢弃的排队请求不发出。收到响应头后，默认只传递 `bytes_stream()` 和一个用于归还名额的发送端。连接器、解析器、连接和响应扩展始终留在原线程。启用 `io_timeout` 后每次只接受一个读取请求，等待读取时同时监听取消。无 `unsafe impl` 或手工声明线程安全的包装。
- 表单复用 Rig 的编码器。保留自定义边界、文件名、MIME、重复字段和二进制数据，替换过期的正文长度和内容类型。仅支持已在内存中的表单。自动重定向策略与默认的 `rig-reqwest` 有差异，模型 URL 应直接指向最终服务。

## 历史测试结果

根目录是 `huacaya` 虚拟工作区，默认构建 `crates/rig-cyper`。基准和契约探针是同一工作区的私有成员。所有正常成员都可脱离 `参考文件/` 独立构建。源码探针的 `[patch]` 和锁文件只用于本地上游对照。[历史结构化结果](verification-linux.json)记录了当时根锁文件的 SHA-256、各套件计数、每批混合请求及两种驱动上的 HTTPS 结果。

在 `Poll` 上测试整个工作区，37 项通过，0 失败，0 跳过。单独测试 `rig-cyper` 时有 33 项，包括 25 项 HTTP 检查、1 项并发、1 项录制响应回放、2 项运行时退出、2 项离线示例和 2 项文档测试。两个数字有重叠，不能相加。下面两条命令需要相邻的 Rig 仓库提供录制响应，并会等待空闲连接测试结束。

```bash
cargo test --locked --workspace --all-features -- --include-ignored
cargo test --locked -p rig-cyper --all-features -- --include-ignored
```

将工作区解压到没有任何参考仓库的独立目录后，使用 Rust 1.97.1 构建了两版宿主示例。默认功能的工作区测试通过 31 项，全部功能通过 34 项。前者跳过空闲测试和稳定版录制回放，后者还跳过候选版录制回放。上面两条命令已在参考仓库齐备的环境中覆盖这些用例。

另将 Cargo 打出的 `rig-cyper-0.1.0.crate` 解压到独立临时目录，按包内清单和锁文件执行全部功能的常规测试，31 项通过。包内包含中英文指南及 [MIT 许可证全文](../crates/rig-cyper/LICENSE)，版权方为 Alpaca Herd。

| 证据 | 结果 |
| --- | --- |
| [HTTP 集成测试](../crates/rig-cyper/tests/http/main.rs) | 合并两版功能后 24 项常规检查通过。覆盖真实 TCP、延迟读取、同连接复用、错误断流、429/503、超时、跨线程迁移、524,301 字节二进制表单往返和候选版限量读取。另有一项 94 秒空闲测试单独执行。 |
| [取消与资源释放](../crates/rig-cyper/tests/http/stable.rs) | 取消发生在请求排队、等待响应头、未读正文、阻塞读取以及 Rig 生成中。HTTP/1.1 服务端观察到连接终止，明文 HTTP/2 观察到 `CANCEL`，另一条流仍完成。自定义 `Rc` 解析器在原线程执行和析构。 |
| [运行时退出](../crates/rig-cyper/tests/shutdown.rs) | 分别检查等待入队、已入队和等待带超时的正文读取。销毁运行时后，排队请求的 Waker 被唤醒，未处理的请求数据释放，调用方拿到错误。 |
| [混合并发](../crates/rig-cyper/tests/concurrency.rs) | 四个调用线程共享一个 Compio 客户端。按请求 ID 对照状态、响应头和正文，分别检查正常结束、取消后服务端收到 EOF 或复位、意外断流只产生一个错误，以及 503 保留诊断信息。 |
| [稳定版示例](../crates/rig-cyper/examples/local_agent.rs)与[候选版应用](../probes/src/bin/rc.rs) | 模拟端点验证用户请求、跨 HTTP 块的 UTF-8、多条合并 SSE、实际工具执行及下一轮工具结果 ID。候选版也在依赖统一启用 `cyper/sync` 时通过。 |
| [上游录制响应](../crates/rig-cyper/tests/recorded.rs) | 从 Rig 的 `v0.47.2` 标签读取 6 份响应，覆盖 OpenAI Responses、Anthropic Messages、Gemini GenerateContent 各一份文本及并行工具调用。两版 Rig 分别用固定长度和 37 字节分块回放，共 24 次请求。对照文本、工具名称、参数及总用量字段。 |
| [HTTPS 检查](../scripts/https.py) | 临时测试 CA 签发服务器证书，CA 只在子进程中受信任。可信地址返回完整 SSE，未信任和主机名不匹配各触发 TLS 握手失败。 |
| [验证脚本](../scripts/verify.sh) | 根工程默认功能、仅 `rig-048` 和全部功能均通过。主工程格式、Clippy 和 rustdoc 检查通过。在受限环境使用 `Poll`，宿主机使用 `IoUring`。 |

### 运行时退出与回归

在另一个执行器上提交请求，让 Compio 在取出请求前结束。原实现连续三次未能结束等待。两版 Rig 都复现了请求入队和带超时的读取入队两种情况。独立探针确认 `async-channel 2.5.0` 的最后一个接收端释放后，通道已关闭，尚存的发送端仍使队列持有回复端。重新轮询也无结果。

传输任务现在先关闭收件队列，再释放其中的请求和一次性回复端。发送端因此能观察到运行时已停止。该处理不改变正常请求的状态码、重试策略或取消协议。调用方仍须持续驱动宿主运行时，暂停驱动时不能指望队列自动超时。

另一次 release 失败发生在测试服务。客户端拿到响应头就取消时，模拟服务仍尝试写正文，遇到 `BrokenPipe` 后退出，下一条请求被重置。使服务端先观察到 EOF 再继续写入，可在宿主上连续三次复现。修正后只给需要正文的阶段发送首块，并保留每个阶段的断开断言。修正后的时序复测 3 次、发布版取消用例 100 次、常规 HTTP 套件 10 轮全部通过。

### 混合负载

在 `Poll` 和 `IoUring` 上分别用 `rig-047`、`rig-048` 运行压力测试。每个客户端在同一 Compio 运行时上最多处理 8 个请求、排队 4 个，4 个调用线程各允许 16 个未完成的请求。每个线程每轮发送 64 个请求，执行 20 轮，分别测试直接读取和 5 秒逐块 I/O 超时。

| 驱动 | 请求总数 | 正常结束 | 主动取消 | 意外断流 | HTTP 503 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Poll | 20,480 | 5,120 | 5,120 | 5,120 | 5,120 |
| IoUring | 20,480 | 5,120 | 5,120 | 5,120 | 5,120 |

每个版本和读取模式分别检查请求 ID、响应内容和错误类别。8 批测试进程的套接字数量在每批前后均为 0。模拟服务为每个请求设置 `Connection: close`，因此该结果反映请求结束后的资源释放。长连接复用和空闲连接回收由其他用例单独验证。

### HTTPS 连接复用

原生 TLS 的短测试曾成功。扩大测试后，Linux 的 `Poll` 路径偶发等待后续 POST 正文，原生 Cyper 也能复现。更换成另一套 HTTP/2 服务时原生 Cyper 和两版 Rig 都通过了对照，故不能把根因归结为某一个上游库。

在同一个启用 HTTP/2 的本地 Hypercorn 服务上，用相同证书按轮交替调用两个版本的测试客户端。服务在发送响应头前等待 4 ms，每个进程分别执行两次“普通、流式、Agent”请求序列。100 次原生 TLS 进程中 4 次超过 5 秒，Rustls 对照为 0 次。该对照用于选择后端，不能解释所有超时或外推到生产环境。

当前适配器显式使用 Rustls 和平台证书校验。优先使用应用已经安装的 Rustls 提供方，缺省在本客户端使用 Rustls 默认的 AWS-LC 实现，不修改进程的默认提供方。测试继续核对未受信任的证书和主机名不匹配均被拒绝。

### SSE 结束和连接复用

Rig 解析到 Chat Completions 的 `[DONE]` 就可以结束生成。HTTP/1.1 的分块传输还需要最后一个零长度块。两者分开发送时，客户端可能先丢弃未读完的 HTTP 响应，下一次请求将使用新连接。这个行为会增加握手次数，三次响应的内容仍然正确。

最初的回环服务把 `[DONE]` 和 HTTP 结束块分别写入。在 `Poll` 上交替执行调试版和 release 版各 40 轮，Rig 0.47.2 的 release 版开启逐块超时后，有 30 轮在流式请求之后换了连接。进一步做了三组对照，每组 20 轮，同时测直接和带超时两种读取方式。

| HTTP/1.1 回包方式 | 直接读取换连接 | 带超时读取换连接 |
| --- | ---: | ---: |
| 有结束原因，由 HTTP 正文结束触发流结束 | 0 / 20 | 0 / 20 |
| 用 `Content-Length` 使最后一个 SSE 字节同时结束正文 | 0 / 20 | 0 / 20 |
| 在 `[DONE]` 后推迟 30 ms 才发 HTTP 结束块 | 20 / 20 | 20 / 20 |

[本地服务](../scripts/local_model.py)将两种预期分别断言。完整响应按已知长度逐事件发送，普通、流式和 Agent 三次请求必须共用连接。提前结束的用例故意让 HTTP/1.1 分块正文保持打开，必须收到旧连接断开的通知，并确认 Agent 使用新连接且成功返回。适配器保持通用字节流接口，不在传输层解析 SSE 或为连接复用而延迟取消。

使用同一组 release 客户端在两种驱动上各运行 100 轮。每种驱动完成 2,400 次完整响应请求，覆盖两版 Rig、HTTP/1.1 和 HTTP/2、直接和带超时两种读取方式。每种驱动另有 1,200 次提前结束场景的请求，其中 400 次是提前结束的 SSE，服务端确认 400 条旧连接均已断开，后续 400 次 Agent 请求全部成功。

### 本地模型验证

[Python 服务](../scripts/local_model.py)只加载本机 GPT-2 的 `model.safetensors`，通过回环地址提供 Chat Completions 格式的 HTTPS 接口。测试先用 `generate()` 生成参考序列，再针对每个请求逐步前向计算，逐 token 验证，流式请求每步发送一条 SSE。[Rust 调用方](../crates/rig-cyper/examples/loopback_model.rs)比较普通响应、逐事件拼接、流结束后返回的文本和不带工具的 Agent 输出。

使用的模型快照为 `607a30d783dfa663caf39e06633721c8d4cfcd7e`。两版 Rig 各测试 HTTP/1.1 与 HTTP/2，两种协议均通过 TLS ALPN 协商。每个版本和协议分别测试直接读取及启用 I/O 超时，每种组合完成普通、流式和 Agent 请求各一次，每种驱动共 24 次推理。每次均核对 8 个 token，参考序列为 `[262, 3139, 286, 262, 4141, 2066, 11, 290]`。工具调用另外使用可控的模拟响应验证，未评估 GPT-2 的工具选择能力。

以下命令从工作区根目录运行。已安装依赖时可跳过第一组命令。首次创建环境需要下载 Python 包。测试脚本只读取已有的本地 GPT-2 快照，不会下载模型或读取云端凭据。

```bash
uv venv --python 3.12 target/gpt2-venv
uv pip install --python target/gpt2-venv/bin/python --torch-backend cpu \
    'torch==2.8.0+cpu' 'transformers==4.57.3' 'hypercorn==0.17.3' 'h2==4.3.0'
```

将 `RIG_CYPER_MODEL_DIR` 指向本地模型目录后运行完整验证。

```bash
export RIG_CYPER_PYTHON="$PWD/target/gpt2-venv/bin/python"
export RIG_CYPER_REUSE_ROUNDS=100
export RIG_CYPER_MODEL_DIR="$HOME/.cache/huggingface/hub/models--gpt2/snapshots/607a30d783dfa663caf39e06633721c8d4cfcd7e"
/bin/bash scripts/verify.sh --full
```

`RIG_CYPER_REUSE_ROUNDS` 用固定响应单独检查 TLS 和连接复用，无需模型文件，只需要 hypercorn 和 h2。每个进程建立两个客户端，各执行普通、流式、Agent 请求。脚本先在 HTTP/1.1 和 HTTP/2 上检查完整响应，再用 `--early-done` 检查 HTTP/1.1 未读完的情况。合成请求与 GPT-2 推理分开计数。

### Tokio 的依赖和运行时

`cargo tree -e normal` 中，适配器的两种单独功能都没有 `reqwest`、`rig-reqwest`，也没有启用 `rig-http/tokio`。后者控制 Rig 内置的 Tokio 回退运行时模块。Hyper 1.13.1、hyper-util 0.1.23 和 h2 0.4.21 仍依赖 Tokio 1.55.1，包含 `rt` 等功能。测试代码显式使用 `Handle::try_current()` 检查运行时上下文。

离线示例在请求前后、流式事件及工具回调中确认有 Compio 上下文且没有当前 Tokio 上下文。Linux 调试二进制的 `nm -C` 结果包含 `Handle::try_current`，未见 Tokio 的 `Builder::build` 或 `Runtime::block_on`。对照用的 Reqwest 二进制能看到这些符号。结合 Cyper 的 `CompioExecutor` 和 `CompioTimer` 实现，这些证据支持所测路径没有额外启动 Tokio。该结论不排除应用的其他依赖自行启动运行时，也不意味着整个进程只有一条操作系统线程。

## 连接池及范围

**迁移后的工作区。** [Cyper 构建器](https://github.com/compio-rs/cyper/blob/a17af9e983dab5676f63556d525411d10757f58f/cyper/src/client.rs#L534-L544)同时设置 HTTP 和连接池计时器，随后由所属 Compio 运行时驱动。[空闲连接测试](../crates/rig-cyper/tests/http/idle.rs)在同一条 HTTP/1.1 连接上完成两次请求。测试保留客户端，等待服务端读到 EOF 后再发送第三次请求，并验证新连接可用。下表取自 Rust 1.100.0 工作区全量运行。

| Linux 驱动 | 设置 250 ms，第二次响应至 EOF | 默认 90 秒，第二次响应至 EOF |
| --- | ---: | ---: |
| Poll | 500 ms | 180.000 秒 |
| IoUring | 499 ms | 179.999 秒 |

两种驱动还验证了 `pool_idle_timeout(None)` 保留克隆句柄间的复用，`pool_max_idle_per_host(0)` 禁用连接池，以及跨过多个扫描周期的 HTTP/2 活跃响应仍可完整读完。默认回收测试允许 210 秒，覆盖两轮扫描。[配置示例](../crates/rig-cyper/README_zh.md#配置共享客户端)说明了空闲超时与 I/O 超时的区别。

**历史对照。** [Cyper 0.9.0](https://github.com/compio-rs/cyper/blob/v0.9.0/cyper/src/client.rs#L527-L532) 和旧源码探针使用的 `3d0b2ce` 均未设置 `pool_timer`。旧测试在 94 秒后发出第三次请求，此时才观察到旧连接关闭。

**上游修复。** 2026 年 12 月 31 日，[Cyper PR #87](https://github.com/compio-rs/cyper/pull/87) 合入 [`a17af9e`](https://github.com/compio-rs/cyper/commit/a17af9e983dab5676f63556d525411d10757f58f)，启用 HTTP/1.1 和 HTTP/2 的连接池计时器，并开放 `pool_idle_timeout` 和 `pool_max_idle_per_host`。该提交晚于 [0.10.0-beta.2 标签](https://github.com/compio-rs/cyper/tree/v0.10.0-beta.2)。两者清单版本相同，代码有差异。

正式迁移前，临时工作区使用该提交和 Compio 0.20.0-beta.2。保留适配器实现，按新版 cyper-core 接口调整 HTTP/2 测试服务器的套接字包装。两种驱动均通过全部六项[上游连接池测试](https://github.com/compio-rs/cyper/blob/a17af9e983dab5676f63556d525411d10757f58f/cyper/tests/pool.rs)。额外对照保持客户端存活，持续驱动运行时，完成两次请求后不再发送第三次请求。

| 驱动 | HTTP/1.1 默认超时，第二次响应到 EOF | HTTP/2 明文回环，配置 250 ms 到连接结束 |
| --- | ---: | ---: |
| Poll | 179.693 秒 | 453 ms |
| IoUring | 179.700 秒 | 450 ms |

HTTP/1.1 对照中两次请求相隔 300 ms。定期扫描与最后一次归还连接的时刻不同步，复用可能使连接在首轮扫描时尚未空闲满 90 秒。**仅观察 94 秒不足以判断是否启用了主动回收。** 这组早期复测只覆盖连接池行为。正式迁移后的测试在服务端读到 EOF 后才发出新请求。

传输验证覆盖本机真实推理、受控模拟服务和上游录制响应。未向公网模型发送内容，未覆盖 WebSocket、HTTP/3、所有代理或所有提供方。传输适配器本身不会放宽 Rig 的工具约束。需要访问 `Rc` 的工具可独立接入[本地工具代理](../crates/rig-compio-tools/README_zh.md)。

## 复查源码与诊断

在工作区根目录运行。仅当需要源码对照或录制响应、且尚未准备相邻仓库时，执行下列准备步骤。它们会检出三个固定快照，并保留 Rig 历史标签。如果同名目录已有工作内容，请另选一组空目录。

```bash
mkdir -p ../参考文件
git clone --no-checkout https://github.com/0xPlaygrounds/rig.git ../参考文件/rig
git clone --no-checkout https://github.com/compio-rs/cyper.git ../参考文件/cyper
git clone --no-checkout https://github.com/compio-rs/compio.git ../参考文件/compio
git -C ../参考文件/rig switch --detach 55796a73bcc9c8de271827ce753844ae6910dfb5
git -C ../参考文件/cyper switch --detach a17af9e983dab5676f63556d525411d10757f58f
git -C ../参考文件/compio switch --detach 65622b6044715f2e1093ffeeea5353e539e880c2
```

两个预期编译失败的用例用于锁定原始 Cyper 的非 `Send` 行为，`--nocapture` 会显示 E0277 和预期的线程保护信息。

```bash
git -C ../参考文件/rig show v0.47.2:crates/rig-http/src/http_client/mod.rs | sed -n '165,219p'
git -C ../参考文件/rig show v0.48.0-rc.5:crates/rig-http/src/http_client/mod.rs | sed -n '407,435p'
git -C ../参考文件/cyper show HEAD:cyper/src/connector.rs | sed -n '20,57p;124,141p'
git -C ../参考文件/cyper show HEAD:cyper-core/src/executor.rs
git -C ../参考文件/cyper show HEAD:cyper/src/client.rs | sed -n '534,544p;589,633p'
cargo test --locked --manifest-path probes/upstream/Cargo.toml
cargo test --locked --manifest-path probes/upstream/Cargo.toml --features sync
cargo test --locked -p cyper-contract-probes -- --nocapture
cargo test --locked -p cyper-contract-probes --features sync -- --nocapture
cargo tree --locked -p rig-cyper -e normal -i tokio
```

相邻仓库用于额外的源码对照与录制响应回放。常规构建通过 Cargo 获取 Git 依赖，无需这些目录。
