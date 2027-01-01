# Contributing to Huacaya

[English](CONTRIBUTING.md) · [简体中文](CONTRIBUTING_zh.md) · [Project overview](README.md)

A small reproducer is especially useful for transport bugs. The [local agent](crates/rig-cyper/examples/local_agent.rs) and [HTTP tests](crates/rig-cyper/tests/http/) exercise Rig without a provider account.

## Set up a development checkout

Use Rust 1.97.1 or later with `rustfmt` and Clippy. Linux verification uses Bash, Python 3.12 or later, a C toolchain, OpenSSL and its development files, and `pkg-config`. The benchmark reads `/proc/self/status`. No cloud API key is required.

```bash
git clone https://github.com/alpaca-herd/huacaya.git
cd huacaya
cargo run --locked --example local_agent
```

The default member is [rig-cyper](crates/rig-cyper/). Put transport changes in `src/transport.rs` and keep interface-specific status and body handling in `src/v047.rs` or `src/v048.rs`. The [probes](probes/) and [benchmarks](bench/) are private development packages. Keep their optional dependencies out of the default adapter.

For [local tools](crates/rig-compio-tools/), keep queueing and cancellation in `src/dispatch.rs`. Both Rig modules include `src/tool.rs`. Run the [article reader tests](examples/read-link/README.md) separately for each interface. The workspace-wide command also exercises both demo binaries.

## Update Cyper

The [workspace manifest](Cargo.toml) tracks Cyper's `master` branch. Builds with `--locked` use the revision recorded in [Cargo.lock](Cargo.lock). To move to a newer revision, run these commands at the repository root.

```bash
cargo update -p cyper
git diff -- Cargo.lock
/bin/bash scripts/verify.sh --full
```

Check that `cyper` and `cyper-core` resolve to the same Git commit and that the workspace uses one Compio version. When updating the optional source comparison, check out the corresponding revision in the sibling repository and review `probes/upstream/Cargo.lock`. The registry package with the same version can lack the pool changes. Cargo strips Git sources during packaging, so use Git or a path for `rig-cyper`. The tool crate can still be packaged independently.

## Choose checks for the change

```bash
cargo fmt --all --check
rustfmt --edition 2024 --check crates/rig-compio-tools/src/tool.rs
cargo test --locked
cargo test --locked -p rig-cyper --no-default-features --features rig-048
cargo test --locked --workspace --all-features
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p rig-cyper --all-features --no-deps
```

The first two test commands exercise each Rig interface on its own. The workspace run checks dependency feature unification. For changes to the thread boundary, also run the [Cyper contract probes](probes/README.md) with and without `sync`.

```bash
/bin/bash scripts/verify.sh
/bin/bash scripts/verify.sh --full
```

The regular [verification script](scripts/verify.sh) checks dependency sources, TLS rejection, examples and short idle timeouts. `--full` adds optimized builds, mixed concurrency, the default idle timeout test (up to 210 seconds) and tests of extracted packages. In a Git checkout, it uses `tar` to export tracked sources with the workspace lockfile. It also tests the independent tool crate’s `.crate` archive. The script does not publish anything.

- The optional [checkout comparison](docs/README.md#upstream-checkouts) needs three pinned sibling repositories. The Rig fixture replay uses the `v0.47.2` tag. Ordinary changes can be tested without them.
- For [local HTTPS and model tests](docs/README.md#local-https-and-inference), set the documented environment variables before running `--full`. Do not include model weights, credentials or recorded conversations in a pull request.
- For performance changes, run the [loopback comparison](bench/README.md) separately from other builds. Report the driver, sample sizes, distributions and cancellation results.

## Report a problem or propose a change

In an [issue](https://github.com/alpaca-herd/huacaya/issues), include the OS, `rustc -Vv`, Rig and Cyper versions, enabled features, Compio driver and a minimal example. Describe whether the error occurred before headers, during body reads or after cancellation. Redact API keys, private endpoints and request data.

For a pull request against `main`, summarize the behavior change, explain how you checked it and list any skipped cases. Add a regression test for a bug fix when possible. Keep the English and Chinese guides consistent when changing a public API. The project uses the [MIT license](LICENSE).
