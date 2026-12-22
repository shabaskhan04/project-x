#!/usr/bin/env bash
# Host benchmark for Cortex. These numbers are host CPU results, not Android.
set -euo pipefail
cd "$(dirname "$0")/.."
. "$HOME/.cargo/env" 2>/dev/null || true
cargo run --release -p jarvis-cortex --bin cortex-bench -- "$@"
