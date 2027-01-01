#!/bin/bash
# Run from any directory. Set CARGO_NET_OFFLINE=true to use cached dependencies.
set -euo pipefail
case "${1:-}" in
    "") full=false ;;
    --full) full=true ;;
    *) echo "usage: $0 [--full]" >&2; exit 2 ;;
esac
cd "$(dirname -- "$0")/.."
export CARGO_TARGET_DIR="$(realpath -m "${CARGO_TARGET_DIR:-$PWD/target}")"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"

# The beta tag and the pool fix have the same manifest version. Check the
# actual source, including transitive cyper-core and the shared runtime.
python3 - <<'PYTHON'
import tomllib
from pathlib import Path

packages = tomllib.loads(Path("Cargo.lock").read_text())["package"]
def single(name):
    matches = [p for p in packages if p["name"] == name]
    if len(matches) != 1:
        raise SystemExit(f"expected one {name} in Cargo.lock, found {len(matches)}")
    return matches[0]

source = single("cyper").get("source", "")
if not source.startswith("git+https://github.com/compio-rs/cyper.git?branch=master#"):
    raise SystemExit(f"expected Cyper master, got {source}")
if single("cyper-core").get("source") != source:
    raise SystemExit("cyper-core must use the same Git commit as cyper")
print(f"{source} on Compio {single('compio')['version']}")
PYTHON

cargo fmt --all --check
# The same source is included once for each published Rig interface.
rustfmt --edition 2024 --check crates/rig-compio-tools/src/tool.rs
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo clippy --locked -p rig-cyper --all-targets --no-default-features --features rig-048 -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p rig-cyper -p rig-compio-tools --no-deps --all-features

# Exercise both individual feature sets and Cargo's additive feature unification.
cargo test --locked
cargo test --locked -p rig-cyper --no-default-features --features rig-048
cargo test --locked --all-features
cargo build --locked --examples
"$CARGO_TARGET_DIR/debug/examples/local_agent"
python3 scripts/https.py "$CARGO_TARGET_DIR/debug/examples/chat"

for feature in rig-047 rig-048; do
    # Run each interface independently, including the Rc-backed tool and
    # the two real HTTP round trips that surround the article fetch.
    cargo test --locked -p rig-compio-tools -p huacaya-read-link \
        --no-default-features --features "$feature"
    tool_tree="$(cargo tree --locked -p rig-compio-tools --no-default-features --features "$feature" -e normal --prefix none)"
    if grep -E '^(rig-cyper|cyper|rig-agent|rig-reqwest|reqwest) v' <<< "$tool_tree"; then
        echo "The local tool proxy unexpectedly depends on a transport or agent implementation" >&2
        exit 1
    fi
    tree="$(cargo tree --locked -p rig-cyper --no-default-features --features "$feature" -e normal --prefix none --format '{p} {f}')"
    if grep -E '^(reqwest|rig-reqwest|native-tls) v|^rig-http v.*tokio' <<< "$tree"; then
        echo "Unexpected bundled transport dependency" >&2
        exit 1
    fi
    grep -E '^(rig-http|cyper|compio|tokio) v' <<< "$tree" | sort -u
done

# A secondary Linux debug-build check. Handle::try_current is the example's probe.
if command -v nm >/dev/null; then
    symbols="$(nm -C --defined-only "$CARGO_TARGET_DIR/debug/examples/local_agent")"
    if grep -E ' [Tt] <?tokio::runtime::(builder::Builder|runtime::Runtime)>?::(new|build|block_on)( |$|::)' <<< "$symbols"; then
        echo "Found a Tokio runtime constructor in the offline example" >&2
        exit 1
    fi
fi

cargo test --locked -p cyper-contract-probes
cargo test --locked -p cyper-contract-probes --features sync
cargo test --locked -p cyper-contract-probes --features rc --bin rc
cargo test --locked -p cyper-contract-probes --features rc,sync --bin rc

# Only the source comparison and upstream recordings need sibling checkouts.
if [[ -d ../参考文件/rig && -d ../参考文件/cyper && -d ../参考文件/compio ]]; then
    cargo test --locked --manifest-path probes/upstream/Cargo.toml
    cargo test --locked --manifest-path probes/upstream/Cargo.toml --features sync
    cargo test --locked --test recorded -- --ignored --nocapture
    cargo test --locked -p cyper-contract-probes --features rc --test recorded -- --ignored --nocapture
else
    echo "Skipping source snapshot probes and recordings (no adjacent reference checkouts)"
fi

if "$full"; then
    cargo test --locked --workspace --all-features
    cargo test --locked -p rig-cyper --all-features --features cyper/sync
    cargo test --locked --release --all-features -p rig-cyper -p rig-compio-tools -p huacaya-read-link
    for feature in rig-047 rig-048; do
        echo "Stress testing $feature"
        RIG_CYPER_STRESS_ROUNDS="${RIG_CYPER_STRESS_ROUNDS:-20}" \
            cargo test --locked -p rig-cyper --no-default-features --features "$feature" --test concurrency -- --nocapture
    done
    cargo test --locked --all-features --test http idle_pool_expiry -- --ignored --nocapture
    # cargo package strips Git sources. Exercise the transport from the
    # workspace sources with their lockfile, and the independent tool crate
    # from its Cargo archive. Include tracked edits when testing locally.
    cargo package --locked -p rig-compio-tools --allow-dirty
    package_id="$(cargo pkgid --locked -p rig-compio-tools)"
    version="${package_id##*[@#]}"
    packages="$CARGO_TARGET_DIR/package"
    archives=("$packages/rig-compio-tools-$version.crate")
    if [[ -e .git ]]; then
        git ls-files -z | tar -czf "$packages/huacaya-source.tar.gz" --null -T -
        archives+=("$packages/huacaya-source.tar.gz")
    else
        echo "Already running from unpacked sources, skipping Git export"
    fi
    python3 - "${archives[@]}" <<'PYTHON'
import subprocess, sys, tarfile, tempfile
from pathlib import Path

for archive in map(Path, sys.argv[1:]):
    with tempfile.TemporaryDirectory(prefix="huacaya-package-") as tmp:
        with tarfile.open(archive, "r:gz") as package:
            package.extractall(tmp, filter="data")
        root = Path(tmp) / archive.stem if archive.suffix == ".crate" else Path(tmp)
        subprocess.run(["cargo", "test", "--locked", "--all-features"], cwd=root, check=True)
PYTHON
    if [[ -n "${RIG_CYPER_MODEL_DIR:-}" || -n "${RIG_CYPER_REUSE_ROUNDS:-}" ]]; then
        # Optimized clients can finish SSE before the HTTP/1.1 end marker.
        # Check both fully consumed and deliberately unfinished messages.
        cargo build --locked --release -p rig-cyper --example loopback_model
        cargo build --locked --release -p cyper-contract-probes --features rc --bin loopback_model_rc
        clients=("$CARGO_TARGET_DIR/release/examples/loopback_model" "$CARGO_TARGET_DIR/release/loopback_model_rc")
        if [[ -n "${RIG_CYPER_REUSE_ROUNDS:-}" ]]; then
            "${RIG_CYPER_PYTHON:-python3}" -B scripts/local_model.py --reuse "$RIG_CYPER_REUSE_ROUNDS" "${clients[@]}"
            "${RIG_CYPER_PYTHON:-python3}" -B scripts/local_model.py --early-done --reuse "$RIG_CYPER_REUSE_ROUNDS" "${clients[@]}"
        fi
        if [[ -n "${RIG_CYPER_MODEL_DIR:-}" ]]; then
            "${RIG_CYPER_PYTHON:-python3}" -B scripts/local_model.py --snapshot "$RIG_CYPER_MODEL_DIR" "${clients[@]}"
        fi
    else
        echo "Skipping optional GPT-2 inference (RIG_CYPER_MODEL_DIR unset)"
    fi
fi
