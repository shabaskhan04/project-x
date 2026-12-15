#!/usr/bin/env bash
# One-time laptop setup for Debian/Ubuntu (also works inside WSL2 Ubuntu).
# Usage: bash scripts/setup-linux.sh
set -euo pipefail
if command -v pacman >/dev/null && ! command -v apt-get >/dev/null; then exec bash "$(dirname "$0")/setup-arch.sh"; fi

echo "== system packages =="
sudo apt-get update
sudo apt-get install -y build-essential cmake pkg-config git curl unzip zstd jq \
  python3 python3-venv python3-pip qemu-user qemu-user-static sqlite3 shellcheck ca-certificates

echo "== Rust toolchain =="
if ! command -v rustup >/dev/null; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
  # shellcheck disable=SC1091
  . "$HOME/.cargo/env"
fi
rustup default stable
rustup component add clippy rustfmt
rustup target add aarch64-linux-android armv7-linux-androideabi
cargo install --locked cargo-ndk cargo-deny cargo-audit || echo "WARN: some cargo tools failed to install; retry later"

echo "== Node (for Codex CLI and the dashboard) =="
if ! command -v node >/dev/null; then
  echo "Install Node 20+ (https://nodejs.org or nvm), then re-run this script."
else
  node --version
fi

echo "== Docker =="
if ! command -v docker >/dev/null; then
  echo "Docker not found. Install Docker Engine (or Docker Desktop with WSL2 integration) before Stage 2/12."
fi

echo "== GitHub CLI (optional) =="
command -v gh >/dev/null || echo "Optional: install 'gh' to create the private repo from the terminal."

echo "Done. Next: bash scripts/setup-ndk.sh   (Android NDK, needed for Stage 0 cross-compiling)"
