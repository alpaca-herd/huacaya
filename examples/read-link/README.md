# ReadLink on one Compio thread

[English](README.md) · [简体中文](README_zh.md) · [Tool guide](../../crates/rig-compio-tools/README.md)

Run either interface from the workspace root. The commands require no provider credentials.

```bash
cargo run --locked -p huacaya-read-link
cargo run --locked -p huacaya-read-link --no-default-features --features rig-048 --bin read-link-rc
```

## What this proves

[ReadLink](src/read_link.rs) holds the application's `Rc<RefCell<AppState>>`. The host, the tool worker, the HTTP client and both loopback endpoints are driven by one Compio runtime. A real Rig agent uses a scripted Chat Completions peer. The article travels over a separate TCP connection. Both HTTP clients use the same `CyperClient` pool.

1. The model endpoint checks the advertised argument schema and requests `read_link({"id":0})` with call ID `article-call`. The host selects the URL from its own article list.
2. The worker clones the `Rc`, borrows the state to copy the URL, releases the borrow and awaits the GET. The [HTTP client future](src/main.rs) is `Send`. The enclosing tool future is `!Send`.
3. The article peer waits for the GET. Before sending any response bytes, the host takes a mutable borrow, verifies that the cache is empty and changes the selection to 1. This orders the events without relying on a sleep.
4. The worker verifies the owner thread and rechecks the article URL. It writes the body to `cache[0]`. The model endpoint checks the original ID and the exact text in Rig’s second request before sending the final reply.

The successful path updates the original article after a selection change. A separate cancellation test drops the pending agent prompt before the full body arrives. The peer must observe EOF or a reset, the cache must remain empty and a second fetch must succeed. A changed URL, an invalid ID and a 503 also leave the cache untouched.

## Why use a proxy?

| Approach | When it fits |
| --- | --- |
| Shared `Arc<Mutex<T>>` | The state itself is `Send` and sharing it across threads is appropriate. Wrapping an existing `Rc` in a mutex does not make the contents movable. |
| [`ToolProxy`](../../crates/rig-compio-tools/src/tool.rs) | The application owns thread-local state and wants Rig to retain control of the agent loop. Each call uses a bounded queue, a reply channel and local scheduling. |
| Drive a state machine in the host | The host needs its own model or tool scheduling policy. The tested scenario works with the existing agent driver. |

Thread safety and borrow safety are independent. Never keep a `Ref` or `RefMut` across an await. For UI cancellation, drop the old run and filter already delivered messages by request ID. Cancellation is cooperative and cannot undo an external side effect.

## Verify

```bash
cargo test --locked -p rig-compio-tools -p huacaya-read-link --no-default-features --features rig-047
cargo test --locked -p rig-compio-tools -p huacaya-read-link --no-default-features --features rig-048
```

The [concrete future checks](src/read_link/tests.rs) require the proxy call and the HTTP future to be `Send`. An ambiguity assertion fails compilation if the local future ever becomes `Send`. [Library doctests](../../crates/rig-compio-tools/src/lib.rs) also exercise the two native compile failures separately. The [worker tests](../../crates/rig-compio-tools/tests/worker.rs) cover queue pressure and shutdown.

The [Linux observation](../../docs/local-tools-linux.json) covers the two Rig versions and two Compio drivers. Each optimized run repeated the 16 non-documentation cases 25 times. These are repeated checks of the same behaviors. The experiment used no live model and made no throughput comparison.

To repeat the optimized non-documentation checks on the current driver, run the loop below. Check the printed `Compio` driver in each run.

```bash
for feature in rig-047 rig-048; do
    for round in {1..25}; do
        cargo test --locked --release --tests -p rig-compio-tools -p huacaya-read-link \
            --no-default-features --features "$feature" -- --nocapture || exit 1
    done
done
```
