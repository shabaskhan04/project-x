#!/usr/bin/env bash
# Project-X interactive one-command setup for Linux laptops.
# Usage: bash scripts/setup-all.sh [--yes] [--run-checks] [--no-checks]
set -euo pipefail
umask 077

ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

ASSUME_YES=0
RUN_CHECKS=""
NDK_VERSION="r26d"

usage() {
  cat <<'EOF'
Usage: bash scripts/setup-all.sh [options]

Interactive, one-command setup for a Project-X source checkout on Linux:
  1. Check and install laptop tools (system packages, Rust targets, cargo tools).
  2. Check or install the Android NDK (needed for Android packages and checks).
  3. Build the Rust gateway.
  4. Configure and start X (required Groq cloud, Telegram and Supabase dashboard).
  5. Optionally run the automated checks.

The script asks before any action that uses sudo or downloads the NDK.
Required service prompts from step 4 accept Enter to stay offline and add later.

Options:
  -y, --yes        Accept the recommended answer for yes/no prompts
                   (checks are still skipped unless --run-checks is given)
      --run-checks Run the automated checks without asking
      --no-checks  Skip the automated checks without asking
  -h, --help       Show this help

Environment:
  XCORE_HOME       Data directory (default: ~/.local/share/project-x)
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    -y | --yes) ASSUME_YES=1 ;;
    --run-checks) RUN_CHECKS=1 ;;
    --no-checks) RUN_CHECKS=0 ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      printf 'setup-all: unknown option: %s\n' "$1" >&2
      usage >&2
      exit 2
      ;;
  esac
  shift
done

say() { printf '%s\n' "$*"; }
warn() { printf 'setup-all: %s\n' "$*" >&2; }
die() { printf 'setup-all: %s\n' "$*" >&2; exit 1; }
step() { printf '\n== [%s] %s ==\n' "$1" "$2"; }

confirm() {
  local prompt=$1 default=$2 reply
  if [ "$ASSUME_YES" = "1" ] || [ ! -t 0 ]; then
    if [ "$default" = "y" ]; then return 0; else return 1; fi
  fi
  while true; do
    if [ "$default" = "y" ]; then
      read -r -p "$prompt [Y/n] " reply || reply=""
    else
      read -r -p "$prompt [y/N] " reply || reply=""
    fi
    reply=${reply:-$default}
    case "$reply" in
      y | Y | yes | YES) return 0 ;;
      n | N | no | NO) return 1 ;;
      *) say "Please answer y or n." ;;
    esac
  done
}

reload_path() {
  if ! command -v cargo >/dev/null 2>&1 && [ -f "$HOME/.cargo/env" ]; then
    # shellcheck disable=SC1091
    . "$HOME/.cargo/env"
  fi
  export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"
}

missing_tools() {
  local c target installed missing_list=()
  for c in cc cmake pkg-config git curl unzip zstd jq python3 sqlite3 shellcheck \
    rustc cargo rustup node npm; do
    command -v "$c" >/dev/null 2>&1 || missing_list+=("$c")
  done
  if command -v rustup >/dev/null 2>&1; then
    installed=$(rustup target list --installed 2>/dev/null || true)
    for target in aarch64-linux-android armv7-linux-androideabi; do
      printf '%s\n' "$installed" | grep -qx "$target" || missing_list+=("rust-target:$target")
    done
  fi
  for c in cargo-ndk cargo-deny cargo-audit; do
    command -v "$c" >/dev/null 2>&1 || missing_list+=("$c")
  done
  if [ "${#missing_list[@]}" -gt 0 ]; then
    printf '%s\n' "${missing_list[@]}"
  fi
}

find_ndk() {
  if [ -n "${ANDROID_NDK_HOME:-}" ] && [ -d "$ANDROID_NDK_HOME" ]; then
    printf '%s\n' "$ANDROID_NDK_HOME"
  elif [ -d "$HOME/android-ndk/android-ndk-$NDK_VERSION" ]; then
    printf '%s\n' "$HOME/android-ndk/android-ndk-$NDK_VERSION"
  fi
}

export_ndk() {
  ANDROID_NDK_HOME=$1
  ANDROID_NDK_ROOT=$1
  export ANDROID_NDK_HOME ANDROID_NDK_ROOT
}

print_list() {
  while IFS= read -r line; do
    [ -n "$line" ] && say "  - $line"
  done
}

reload_path

DATA_DIR="${XCORE_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/project-x}"
say "Project-X interactive setup"
say "Repository: $ROOT"
say "Data dir:   $DATA_DIR"
if [ -r /etc/os-release ]; then
  # shellcheck disable=SC1091
  . /etc/os-release
  say "System:     ${PRETTY_NAME:-Linux} ($(uname -m))"
fi
avail_kb=$(df -Pk "$ROOT" | awk 'NR==2 {print $4}')
if [ -n "${avail_kb:-}" ] && [ "$avail_kb" -lt 3145728 ]; then
  warn "Only $((avail_kb / 1024)) MiB free on this filesystem. Checks need about 3 GiB free."
  say "Free space first (for example: cargo clean, or remove old files) if a step fails."
fi

step "1/5" "Laptop tools"
missing_out=$(missing_tools || true)
if [ -z "$missing_out" ]; then
  say "Required tools and Android Rust targets are already installed."
else
  say "Missing or not on PATH:"
  printf '%s\n' "$missing_out" | print_list
  if confirm "Install or refresh laptop tools with scripts/setup-linux.sh (uses sudo)?" y; then
    if [ ! -f scripts/setup-linux.sh ]; then
      die "scripts/setup-linux.sh is missing."
    fi
    bash scripts/setup-linux.sh || die "Tool setup failed. Fix the error above, then re-run."
    reload_path
  else
    warn "Skipping tool installation. Missing tools may block later steps."
  fi
fi
if ! command -v cargo >/dev/null 2>&1; then
  die "Rust/cargo is still missing. Install the laptop tools, then re-run."
fi
if ! command -v cc >/dev/null 2>&1; then
  die "A C compiler is still missing. Install the laptop tools, then re-run."
fi

step "2/5" "Android NDK"
ndk=$(find_ndk || true)
if [ -n "$ndk" ]; then
  export_ndk "$ndk"
  say "NDK already present: $ndk"
else
  if confirm "Download Android NDK $NDK_VERSION now (about 600 MB)?" y; then
    bash scripts/setup-ndk.sh "$NDK_VERSION" || warn "NDK setup did not finish. Laptop X still works; Android packaging needs the NDK."
    reload_path
    ndk=$(find_ndk || true)
    if [ -n "$ndk" ]; then
      export_ndk "$ndk"
      say "NDK ready: $ndk"
    else
      warn "NDK is still missing. Install it later with: bash scripts/setup-ndk.sh"
    fi
  else
    warn "Skipping NDK. Laptop X still works; Android packaging needs it later."
  fi
fi

step "3/5" "Build gateway"
if [ -f Cargo.toml ]; then
  say "Building jarvis-gateway (locked)..."
  cargo build --locked -p jarvis-gateway --bin jarvis
  [ -x "$ROOT/target/debug/jarvis" ] || die "Build did not produce target/debug/jarvis."
  say "Gateway binary ready: $ROOT/target/debug/jarvis"
elif [ -x "$ROOT/jarvis" ]; then
  say "Using prebuilt gateway: $ROOT/jarvis"
else
  die "No Cargo.toml and no prebuilt jarvis binary found."
fi

step "4/5" "Configure and start X"
say "Answer the next prompts for required Groq cloud, Telegram and Supabase dashboard."
say "Press Enter to stay offline and add them later with: xcore setup"
bash "$ROOT/xcore.sh" setup

step "5/5" "Verification"
do_checks=0
if [ "$RUN_CHECKS" = "1" ]; then
  do_checks=1
elif [ "$RUN_CHECKS" = "" ]; then
  if confirm "Run full automated checks now (takes several minutes)?" n; then
    do_checks=1
  fi
fi
if [ "$do_checks" = "1" ]; then
  if ! command -v cargo-deny >/dev/null 2>&1; then
    die "cargo-deny is missing. Re-run setup and install laptop tools, then run: bash scripts/check.sh"
  fi
  bash scripts/check.sh
  cargo test -p jarvis-gateway --lib offline_acceptance_scenario -- --nocapture
  python3 -m unittest tools/worker/test_worker.py
  say "Automated checks passed."
else
  say "Skipped. Run later with: bash scripts/check.sh"
fi

say ""
say "Setup complete."
say "In this terminal, run:"
say "  export PATH=\"\$HOME/.local/bin:\$PATH\""
say "Then use X:"
say "  xcore                open interactive chat"
say "  xcore status         check the gateway"
say "  xcore diagnose       check dependencies and services"
say "  xcore backup         write a private local archive"
say "  xcore setup          change cloud, Telegram or dashboard settings"
if [ -f "$ROOT/dashboard/.env.local" ]; then
  say "  xcore dashboard      start the local dashboard preview"
fi
