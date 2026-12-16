#!/usr/bin/env bash
# One command for the Linux owner pre-test: tools, NDK, checks and X launch.
# Usage: bash scripts/pretest-linux.sh
set -euo pipefail
cd "$(dirname "$0")/.."

need_kb=$((3 * 1024 * 1024))
avail_kb=$(df -Pk . | awk 'NR==2 {print $4}')
if [ "${avail_kb:-0}" -lt "$need_kb" ]; then
  echo "Need about 3 GB free disk space in $PWD." >&2
  echo "Free space (for example with 'cargo clean'), then run this script again." >&2
  exit 1
fi

echo "== 1/4 Setup tools =="
bash scripts/setup-linux.sh

echo "== 2/4 Load Rust =="
if ! command -v cargo >/dev/null 2>&1 && [ -f "$HOME/.cargo/env" ]; then
  # shellcheck disable=SC1091
  . "$HOME/.cargo/env"
fi
command -v cargo >/dev/null 2>&1 || { echo "cargo is not available after setup." >&2; exit 1; }

echo "== 3/4 Android NDK =="
bash scripts/setup-ndk.sh
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$HOME/android-ndk/android-ndk-r26d}"
export ANDROID_NDK_ROOT="${ANDROID_NDK_ROOT:-$ANDROID_NDK_HOME}"

echo "== 4/4 Automated checks =="
bash scripts/check.sh
cargo test -p jarvis-gateway --lib offline_acceptance_scenario -- --nocapture
python3 -m unittest tools/worker/test_worker.py

export XCORE_HOME="${XCORE_HOME:-$HOME/.local/share/project-x-alpha}"
mkdir -p "$XCORE_HOME"
chmod 700 "$XCORE_HOME"

echo "== Launch X =="
exec bash xcore.sh
