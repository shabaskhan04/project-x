#!/bin/bash
set -euo pipefail
for abi in aarch64 armv7; do
  test -f "dist/jarvis-0.1.0-$abi.tar.zst"
  test -f "dist/jarvis-cortex-0.1.0-$abi.tar.zst"
  test -f "dist/jarvis-local-inference-0.1.0-$abi.tar.zst"
  tmp=$(mktemp -d target/test.XXXXXXXX)
  trap 'rm -rf "$tmp"' EXIT
  tar -xf "dist/jarvis-0.1.0-$abi.tar.zst" -C "$tmp"
  (
    cd "$tmp"
    sha256sum -c SHA256SUMS >/dev/null
    test -x install.sh
    test -x setup-wizard.sh
    test -x unified-install.sh
    head -n 1 setup-wizard.sh | grep -q '^#!/system/bin/sh'
    for bin in jarvis-cli jarvisd whisper espeak-ng; do
      test -x "$bin"
      readelf -h "$bin" | grep -qi "Machine:.*${abi%v7}"
    done
    # Standard Primary is lightweight: no conversational inference binaries
    # and no local model profile.
    test ! -e llama-server
    test ! -e llama-embedding
    test ! -e profiles
    grep -aq "jarvis.sock" jarvis-cli
    test "$(stat -c%s jarvisd)" -le 25000000
    python3 - <<'PY'
import json, hashlib, pathlib
root = pathlib.Path('.')
assert json.load(open('manifest.json')) == {
 str(f): hashlib.sha256(f.read_bytes()).hexdigest()
 for f in root.rglob('*') if f.is_file() and str(f) != 'manifest.json'}
assert not list(root.rglob('*.gguf'))
PY
  )
  rm -rf "$tmp"
  tmp=$(mktemp -d target/test.XXXXXXXX)
  tar -xf "dist/jarvis-cortex-0.1.0-$abi.tar.zst" -C "$tmp"
  (
    cd "$tmp"
    sha256sum -c SHA256SUMS >/dev/null
    for bin in cortexd cortex-bench; do
      test -x "$bin"
      readelf -h "$bin" | grep -qi "Machine:.*${abi%v7}"
    done
    test -x start-cortex.sh
    test -x setup-wizard.sh
    test -x unified-install.sh
    head -n 1 setup-wizard.sh | grep -q '^#!/system/bin/sh'
    test -f deploy/cortex/cortex.env.example
    test -f deploy/cortex/primary.env.example
    test -f scripts/cortex-android-install.sh
    test "$(stat -c%s cortexd)" -le 25000000
    python3 - <<'PY'
import json, hashlib, pathlib
root = pathlib.Path('.')
assert json.load(open('manifest.json')) == {
 str(f): hashlib.sha256(f.read_bytes()).hexdigest()
 for f in root.rglob('*') if f.is_file() and str(f) != 'manifest.json'}
assert not list(root.rglob('*.gguf'))
PY
  )
  rm -rf "$tmp"
  tmp=$(mktemp -d target/test.XXXXXXXX)
  tar -xf "dist/jarvis-local-inference-0.1.0-$abi.tar.zst" -C "$tmp"
  (
    cd "$tmp"
    sha256sum -c SHA256SUMS >/dev/null
    for bin in llama-server llama-embedding; do
      test -x "$bin"
      readelf -h "$bin" | grep -qi "Machine:.*${abi%v7}"
      readelf -d "$bin" | grep -qi "NEEDED.*libc.so"
    done
    test -f profiles/s1.toml
    test -x fetch-models
    test -f README-local-inference.md
    python3 - <<'PY'
import json, hashlib, pathlib
root = pathlib.Path('.')
assert json.load(open('manifest.json')) == {
 str(f): hashlib.sha256(f.read_bytes()).hexdigest()
 for f in root.rglob('*') if f.is_file() and str(f) != 'manifest.json'}
assert not list(root.rglob('*.gguf'))
PY
  )
  rm -rf "$tmp"
done
