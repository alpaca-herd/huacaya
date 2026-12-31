#!/bin/bash
set -euo pipefail
bench_dir="$(cd "$(dirname -- "$0")" && pwd)"
# Keep --output relative to the caller. Build each backend in isolation.
export CARGO_TARGET_DIR="$(realpath -m "${CARGO_TARGET_DIR:-$bench_dir/../target}")"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"
for backend in compio reqwest; do
    cargo build --manifest-path "$bench_dir/../Cargo.toml" -p rig-cyper-bench \
        --locked --release --no-default-features --features "$backend" --bin "$backend"
done
python3 "$bench_dir/run.py" "$@"
