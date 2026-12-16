#!/usr/bin/env bash
# The single gate every stage must pass. Safe to run before any code exists.
set -uo pipefail
cd "$(dirname "$0")/.."
fail=0
step() { echo; echo "== $* =="; }

if [ ! -f Cargo.toml ]; then
  echo "No Cargo.toml yet (Stage 0 creates the workspace). Nothing to check."
  exit 0
fi

step "format";  cargo fmt --all -- --check || fail=1
step "clippy";  cargo clippy --workspace --all-targets -- -D warnings || fail=1
step "tests";   cargo test --workspace || fail=1
step "probe"; ci/probe-test.sh timeout 30 sh tools/probe.sh || fail=1
step "setup-all"; bash ci/setup-all-test.sh || fail=1
step "model download integrity"; ci/models.sh || fail=1
step "NDK temporary files"; bash ci/ndk-test.sh >/dev/null || fail=1

step "cargo deny"
PATH="$PATH:$HOME/.cargo/bin" cargo deny check licenses || fail=1
if command -v cargo-audit >/dev/null; then
  step "cargo audit"; cargo audit || echo "WARN: cargo audit reported issues (review)"
fi

# Canary rule: tests plant this string as a fake vault secret. It must never appear in logs or outputs.
CANARY="JARVIS_CANARY_SECRET_7f3a91"
step "canary secret must not leak"
leaks=$(grep -rIl --exclude-dir=.git --exclude-dir=target --exclude-dir=node_modules \
        --exclude='*.rs' --exclude='*.md' --exclude='check.sh' "$CANARY" . 2>/dev/null || true)
if [ -d target/jarvis-test-logs ]; then
  leaks="$leaks $(grep -rIl "$CANARY" target/jarvis-test-logs 2>/dev/null || true)"
fi
if [ -n "${leaks// /}" ]; then echo "LEAK: canary found in: $leaks"; fail=1; else echo "no leaks found"; fi

echo
if [ $fail -eq 0 ]; then echo "ALL CHECKS PASSED"; else echo "CHECKS FAILED"; fi
exit $fail
