# Local tools and transport verification

[Huacaya](../README.md) · [中文详细报告](verification.md) · [Tool data](local-tools-linux.json) · [Transport data](verification-linux.json) · [Benchmarks](../bench/README.md)

## Cyper Git baseline

The [workspace](../Cargo.toml) tracks Cyper `master`. The [lockfile](../Cargo.lock) selects [`a17af9e`](https://github.com/compio-rs/cyper/commit/a17af9e983dab5676f63556d525411d10757f58f) for both `cyper` and `cyper-core`, with Compio `0.20.0-beta.2` from crates.io. The host, transport and local tools must use a compatible runtime. See [updating Cyper](../CONTRIBUTING.md#update-cyper) for the upgrade and packaging procedure.

On January 1, 2027, all 68 workspace checks passed on each of Linux `Poll` and `IoUring` with Rust 1.100.0. The run included the default pool timeout, both Rig recording replays and the thread-local tool examples. All 68 checks also passed on Rust 1.97.1 with `Poll`. On Rust 1.97.1, external test applications for both Rig interfaces ran the pool configuration example using a path dependency and then a Git dependency on local Huacaya `main`. Separate hosts ran the file-reading tool without Cyper. No live model service was contacted.

The [Git baseline results](cyper-master-linux.json) record the lockfile hash and separate the suites below. Some cases also occur in the workspace run.

| Check | Result with Cyper `a17af9e` |
| --- | --- |
| Mixed requests on two drivers and two Rig versions | 40,960 requests with equal numbers of completions, cancellations, truncations and 503 responses. All eight batches returned to their initial socket count. |
| Pool and HTTP/2 cancellation | Five release tests ran 25 times per driver. All 250 executions passed. |
| Loopback HTTPS | 4,800 requests with fully consumed responses. In separate tests, 800 early SSE endings closed the unfinished connection and all 800 follow-up calls succeeded. |
| Offline GPT-2 | 48 requests over HTTP/1.1 and HTTP/2 matched the eight-token reference. |
| Isolated archives | 36 regular transport checks passed from workspace sources. The two opt-in cases ran in the full suite. The extracted tool crate passed all 16 checks. |

## Local tools

The [article reader](../examples/read-link/README.md) runs a genuine Rig agent with a scripted model endpoint and a separate loopback article server. The native tool and its future have independent thread bounds. [Compile-fail tests](../crates/rig-compio-tools/src/lib.rs) isolate each one. The actual GET future is `Send`, while the surrounding `ReadLink::call` holds an `Rc<RefCell<AppState>>` across the await and is `!Send`.

[`ToolProxy`](../crates/rig-compio-tools/src/tool.rs) satisfies Rig’s native `Tool` contract. It forwards arguments and a dispatch-scoped context to a [Compio worker](../crates/rig-compio-tools/src/dispatch.rs). The worker returns a typed result and host metadata on a per-call channel. Only the worker owns the tool. The caller can drop a pending prompt to cancel the local future. The article server observes the disconnection and the next request can finish.

Before the Git migration, the workspace with local tools passed 63 checks with ignored cases enabled on Linux `Poll`. The isolated per-interface suites also ran on Rust 1.97.1. See the [tool results](local-tools-linux.json) and [guide](../crates/rig-compio-tools/README.md). The December 31 transport measurements below refer to the earlier [baseline](https://github.com/alpaca-herd/huacaya/commit/73199da50f41aa0c74889948378d864ce127f43f).

## What crosses a thread boundary?

Rig’s native HTTP client must be shareable and return movable futures. Cyper on the locked Git revision normally holds a thread-local client. With `cyper/sync`, a raw send future can pass the type check and still panic in the connector's thread guard if first polled on another thread.

The [transport](../crates/rig-cyper/src/transport.rs) keeps the client and send futures on the Compio runtime that created them. A bounded queue accepts owned HTTP requests. Each response has its own reply channel. Closing the runtime drains queued reply senders so callers wake up even when client handles still exist.

| Path | What moves | What stays with the owner |
| --- | --- | --- |
| Submission | Request bytes, headers and reply channel | Cyper client, connector, resolver and sending future |
| Default response | Response head, byte stream and a token that holds the request slot | Network connection and pool |
| Timed response | Response head and a handle to request one more chunk | Response stream and I/O timer |

A body keeps a slot until end of stream, failure or drop. Dropping an outstanding request signals cancellation. A queued request cancelled before service can be skipped without sending it. The adapter cannot recall work a provider has already accepted.

The [0.47 implementation](../crates/rig-cyper/src/v047.rs) turns non-2xx statuses into detailed errors. The [0.48 release candidate implementation](../crates/rig-cyper/src/v048.rs) returns all statuses so Rig can apply its policy. Both disable automatic redirects.

## Earlier transport measurements

The December 31, 2026 measurements used Manjaro Linux x86_64, kernel 6.18.68-1-MANJARO, Rust 1.100.0 and a separate Rust 1.97.1 toolchain. The two Rig versions used Cyper 0.9.0, Compio 0.19.2 and hyper-util 0.1.23.

| Check | Observed result |
| --- | --- |
| All workspace features, including ignored tests | 37 passed on `Poll` with the reference checkouts available. A separate checkout without the references passed 34 regular tests and skipped 3 opt-in cases. |
| [Mixed requests](../crates/rig-cyper/tests/concurrency.rs) | 40,960 across `Poll` and `IoUring`, evenly split among success, cancellation, truncation and HTTP 503. All eight batches returned to their initial process socket count. |
| [HTTPS](../scripts/https.py) | A trusted loopback certificate streamed successfully. Untrusted and mismatched certificates were rejected. |
| [Connection reuse](../scripts/local_model.py) | 4,800 requests grouped into triples that reused a connection. In separate HTTP/1.1 tests, the server observed 800 disconnections after early SSE completion, and 800 follow-up agent requests succeeded. |
| [Recorded responses](../crates/rig-cyper/tests/recorded.rs) | Six Rig recordings for OpenAI, Anthropic and Gemini, replayed using two body framings on two Rig versions. |
| [Offline inference](../crates/rig-cyper/examples/loopback_model.rs) | 48 GPT-2 requests over HTTP/1.1 and HTTP/2. Each matched an eight-token reference. Tool calls were checked separately using scripted replies. |

The HTTPS checks distinguish complete responses from early SSE completion. Rig can stop at `[DONE]` before an HTTP/1.1 chunk terminator arrives. Discarding that unfinished connection and opening a new one is expected. Timed and untimed clients are both tested.

The [loopback demo](../crates/rig-cyper/examples/local_agent.rs) checks for Compio and the absence of a current Tokio runtime during requests, stream events and tool callbacks. Hyper’s dependency graph includes Tokio. Other application dependencies may start their own runtimes. No live provider was called in this validation.

## Idle connections

The [current builder](https://github.com/compio-rs/cyper/blob/a17af9e983dab5676f63556d525411d10757f58f/cyper/src/client.rs#L534-L544) installs the Compio timer for the connection pool. The [HTTP/1.1 test](../crates/rig-cyper/tests/http/idle.rs) reuses a socket, keeps the client alive and waits for EOF before sending another request. It then verifies that a fresh connection works. An open HTTP/2 response survives multiple idle scans and finishes before the server observes connection shutdown.

| Linux driver | 250 ms threshold | Default 90 s threshold |
| --- | ---: | ---: |
| Poll | 500 ms | 180.000 s |
| IoUring | 499 ms | 179.999 s |

Each value comes from the Rust 1.100.0 workspace run and measures from the second response to EOF. A scan can run before the most recently returned connection has reached its idle threshold. The test allows 210 seconds for two default scans. The [builder guide](../crates/rig-cyper/README.md#configure-a-shared-client) also covers disabling expiry while retaining reuse and disabling pooling entirely.

On December 31, 2026, [Cyper PR #87](https://github.com/compio-rs/cyper/pull/87) added the pool timer and overrides for idle timeout and maximum idle connections per host. [Commit `a17af9e`](https://github.com/compio-rs/cyper/commit/a17af9e983dab5676f63556d525411d10757f58f) came after the [0.10.0-beta.2 tag](https://github.com/compio-rs/cyper/tree/v0.10.0-beta.2). The tag and this commit both report version `0.10.0-beta.2`. Only the later commit includes the pool change.

An earlier standalone experiment used this commit and Compio 0.20.0-beta.2. All six [upstream pool tests](https://github.com/compio-rs/cyper/blob/a17af9e983dab5676f63556d525411d10757f58f/cyper/tests/pool.rs) passed on both drivers. A follow-up test kept the client alive after two requests spaced 300 ms apart. With no third request, the HTTP/1.1 connection closed about 179.7 seconds after the second response. A periodic scan can miss a recently reused socket on its first pass. Observing 94 seconds alone cannot establish that eviction is missing. A separate cleartext HTTP/2 test with a 250 ms idle timeout observed closure after 450–453 ms. These results cover the pool change only.

## Reproduction

Start with the [contributor checks](../CONTRIBUTING.md). The following optional checks use sibling source repositories or a local model. Run commands from the Huacaya root.

### Upstream checkouts

For a new checkout, prepare the following three directories under the sibling directory `参考文件`. If you already have work in those directories, use a separate parent directory for this exercise. The [contract probes](../probes/README.md) use the same Cyper revision as the workspace, together with local snapshots of Rig and Compio.

```bash
mkdir -p ../参考文件
git clone --no-checkout https://github.com/0xPlaygrounds/rig.git ../参考文件/rig
git clone --no-checkout https://github.com/compio-rs/cyper.git ../参考文件/cyper
git clone --no-checkout https://github.com/compio-rs/compio.git ../参考文件/compio
git -C ../参考文件/rig switch --detach 55796a73bcc9c8de271827ce753844ae6910dfb5
git -C ../参考文件/cyper switch --detach a17af9e983dab5676f63556d525411d10757f58f
git -C ../参考文件/compio switch --detach 65622b6044715f2e1093ffeeea5353e539e880c2
```

```bash
cargo test --locked --workspace --all-features -- --include-ignored
cargo test --locked --manifest-path probes/upstream/Cargo.toml
cargo test --locked --manifest-path probes/upstream/Cargo.toml --features sync
```

The first command includes the default pool timeout and the two recorded-response tests. To inspect the default Cyper type failures separately, see [the probes guide](../probes/README.md).

### Local HTTPS and inference

The optional HTTPS fixture needs Hypercorn and h2. The inference test also needs PyTorch, Transformers and an existing GPT-2 safetensors snapshot. The [test server](../scripts/local_model.py) loads local files only. The environment setup below downloads Python packages and uses the CPU build of PyTorch.

```bash
uv venv --python 3.12 target/gpt2-venv
uv pip install --python target/gpt2-venv/bin/python --torch-backend cpu \
    'torch==2.8.0+cpu' 'transformers==4.57.3' 'hypercorn==0.17.3' 'h2==4.3.0'

export RIG_CYPER_PYTHON="$PWD/target/gpt2-venv/bin/python"
export RIG_CYPER_REUSE_ROUNDS=100
export RIG_CYPER_MODEL_DIR="$HOME/.cache/huggingface/hub/models--gpt2/snapshots/607a30d783dfa663caf39e06633721c8d4cfcd7e"
/bin/bash scripts/verify.sh --full
```

Adjust the snapshot path to your local directory or omit `RIG_CYPER_MODEL_DIR` for synthetic HTTPS tests only. See the [detailed notes](verification.md) for the controlled TLS comparisons, timeout behavior and benchmark limitations.
