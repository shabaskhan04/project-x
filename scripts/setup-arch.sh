#!/usr/bin/env bash
# One-time laptop setup for Arch-based systems (Omarchy, Arch, EndeavourOS, Manjaro).
# Usage: bash scripts/setup-arch.sh
set -euo pipefail

echo "== system packages =="
if command -v omarchy >/dev/null 2>&1; then
  echo "Omarchy detected: skipping the full system upgrade. Run 'omarchy update' when convenient."
else
  sudo pacman -Syu --needed --noconfirm
fi
sudo pacman -S --needed --noconfirm base-devel cmake pkgconf git curl unzip zstd jq \
  python python-pip sqlite shellcheck ca-certificates qemu-user github-cli nodejs npm || {
  echo "Package install failed. Update the system first (on Omarchy: 'omarchy update'), then re-run this script." >&2
  exit 1
}

echo "== Rust toolchain (rustup) =="
if ! command -v rustup >/dev/null; then
  sudo pacman -S --needed --noconfirm rustup
fi
rustup default stable
rustup component add clippy rustfmt
rustup target add aarch64-linux-android armv7-linux-androideabi
cargo install --locked cargo-ndk cargo-deny cargo-audit || echo "WARN: some cargo tools failed; retry later"

echo "== Docker =="
if ! command -v docker >/dev/null; then
  echo "Docker not found. On Omarchy install it from the menu (Install > Development > Docker) or: sudo pacman -S docker docker-compose && sudo systemctl enable --now docker && sudo usermod -aG docker \$USER (then log out/in)."
else
  docker --version
fi

echo "== qemu user emulation =="
echo "For running aarch64/armv7 binaries on the laptop you may also want the AUR package 'qemu-user-static-bin' (or 'qemu-user-static') plus binfmt support. Only needed from Stage 0's emulation step; the agent will tell you."

echo "Done. Next: bash scripts/setup-ndk.sh"
