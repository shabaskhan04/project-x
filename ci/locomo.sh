#!/bin/sh
set -eu
mkdir -p target
file=target/locomo10.json
if [ ! -f "$file" ]; then
    curl -fsSL --max-time 60 https://raw.githubusercontent.com/snap-research/locomo/main/data/locomo10.json -o "$file.tmp"
    mv "$file.tmp" "$file"
fi
echo "79fa87e90f04081343b8c8debecb80a9a6842b76a7aa537dc9fdf651ea698ff4  $file" | sha256sum -c -
cargo run --release -p jarvis-storage --bin jarvis -- eval locomo < "$file"
