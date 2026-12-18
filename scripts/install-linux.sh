#!/usr/bin/env bash
# Project-X no-root Linux installer.
#
# Works from a fresh source checkout or from an extracted Linux release
# package. It never uses sudo. Required services are configured by setup or later.
set -euo pipefail
umask 077

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
DATA_DIR="${XCORE_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/project-x}"
say() { printf '%s\n' "$*"; }
die() { printf 'install-linux: %s\n' "$*" >&2; exit 1; }

say "== Project-X Linux installer =="
arch=$(uname -s)-$(uname -m)
say "Host: $arch"
case "$(uname -m)" in
  x86_64 | amd64 | aarch64 | arm64) ;;
  *) say "Warning: this architecture is not a published Linux candidate ($(uname -m))." ;;
esac

# Available RAM check (warning only; the gateway is small).
if [ -r /proc/meminfo ]; then
  mem_kb=$(awk '/MemAvailable:/ {print $2}' /proc/meminfo)
  if [ -n "${mem_kb:-}" ]; then
    say "Available RAM: $((mem_kb / 1024)) MiB"
    if [ "$mem_kb" -lt 524288 ]; then
      say "Note: less than 512 MiB is available. Keep local models unloaded."
    fi
  fi
fi
# Free space in the chosen data filesystem (need at least 200 MiB).
mkdir -p "$DATA_DIR"
chmod 700 "$DATA_DIR"
free_kb=$(df -Pk "$DATA_DIR" | awk 'NR==2 {print $4}')
if [ -n "${free_kb:-}" ] && [ "$free_kb" -lt 204800 ]; then
  die "At least 200 MiB free space is needed in $DATA_DIR (found $((free_kb / 1024)) MiB)."
fi
say "Private data directory: $DATA_DIR"

if [ -x "$ROOT/jarvis" ] && [ ! -f "$ROOT/Cargo.toml" ] && [ -f "$ROOT/xcore.sh" ]; then
  say "== Extracted release package detected =="
  command -v sha256sum >/dev/null 2>&1 || die "sha256sum is required."
  if [ -f "$ROOT/SHA256SUMS" ]; then
    (cd "$ROOT" && sha256sum -c SHA256SUMS >/dev/null) || die "Package checksum verification failed."
    say "Package checksums verified."
  fi
  APP_DIR="$DATA_DIR/app"
  rm -rf "$APP_DIR"
  mkdir -p "$APP_DIR"
  cp -R "$ROOT"/. "$APP_DIR"/
  chmod 700 "$APP_DIR"
  chmod 755 "$APP_DIR/jarvis" "$APP_DIR/xcore.sh" "$APP_DIR/scripts/install-linux.sh" 2>/dev/null || true
else
  say "== Source checkout detected =="
  if ! command -v cargo >/dev/null 2>&1 && [ -f "$HOME/.cargo/env" ]; then
    # shellcheck disable=SC1091
    . "$HOME/.cargo/env"
  fi
  command -v cargo >/dev/null 2>&1 || die "Rust is missing. Run 'bash scripts/setup-linux.sh' first, then retry."
  command -v cc >/dev/null 2>&1 || die "A C compiler (build-essential) is required for the first build."
  say "== Building the gateway =="
  (cd "$ROOT" && cargo build --locked -p jarvis-gateway --bin jarvis)
  [ -x "$ROOT/target/debug/jarvis" ] || die "Build did not produce target/debug/jarvis."
  APP_DIR="$ROOT"
fi

export XCORE_HOME="$DATA_DIR"
say "== First-run setup =="
bash "$APP_DIR/xcore.sh" setup
say ""
say "Installed. Next commands:"
say "  xcore chat \"calculate 24 * 7\""
say "  xcore status"
say "  xcore diagnose"
say "  xcore backup"
say "  xcore configure"
