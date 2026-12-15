#!/usr/bin/env bash
set -euo pipefail
fetch=$PWD/release/fetch-models
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
cd "$temp"
export PATH="$temp:$PATH"
cat >curl <<'SH'
#!/bin/sh
set -eu
while [ "$1" != -C ]; do shift; done
[ "$2" = - ] && [ "$3" = -o ]
if [ -e "$4" ]; then
    printf end >>"$4"
else
    printf start >"$4"
    exit 18
fi
SH
chmod +x curl
url=https://invalid.example/model
hash=$(printf startend | sha256sum | cut -c1-64)
if sh "$fetch" chat.gguf "$url" "$hash"; then exit 1; fi
sh "$fetch" chat.gguf "$url" "$hash"
sh "$fetch" chat.gguf "$url" "$hash"
bad=$(printf mismatch | sha256sum | cut -c1-64)
for attempt in 1 2; do
    if sh "$fetch" chat.gguf "$url" "$bad"; then exit 1; fi
done
test "$(cat models/chat.gguf)" = startend
test ! -e "models/chat.gguf.$bad.part"
if sh "$fetch" ../chat.gguf "$url" "$hash"; then exit 1; fi
if sh "$fetch" chat.gguf http://invalid.example "$hash"; then exit 1; fi
