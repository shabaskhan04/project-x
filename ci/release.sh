#!/bin/bash
set -euo pipefail
for abi in aarch64 armv7; do
  test -f "dist/jarvis-0.1.0-$abi.tar.zst"
  tmp=$(mktemp -d target/test.XXXXXXXX)
  trap 'rm -rf "$tmp"' EXIT
  tar -xf "dist/jarvis-0.1.0-$abi.tar.zst" -C "$tmp"
  (
    cd "$tmp"
    sha256sum -c SHA256SUMS >/dev/null
    for bin in jarvis-cli jarvisd llama-server llama-embedding whisper espeak-ng; do
      test -x "$bin"
      readelf -h "$bin" | grep -qi "Machine:.*${abi%v7}"
    done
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
done
