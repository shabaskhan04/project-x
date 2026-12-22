#!/usr/bin/env bash
# Cortex/graph/agent test gate.
set -euo pipefail
cd "$(dirname "$0")/.."
. "$HOME/.cargo/env" 2>/dev/null || true
cargo test -p jarvis-graph -p jarvis-agents -p jarvis-cortex "$@"
