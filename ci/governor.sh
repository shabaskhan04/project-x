#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.."
cargo build --release --bin jarvisd
work=$(mktemp -d)
trap 'rm -f "$work"/{services.toml,heartbeat,rss,stats}; rmdir "$work"' EXIT
: > "$work/services.toml"
cc -Os -Wall -Werror ci/rss.c -o "$work/rss"
status=0
time "$work/rss" timeout 12 target/release/jarvisd "$work/services.toml" "$work/heartbeat" > "$work/stats" || status=$?
test "$status" = 124
test "$(cat "$work/heartbeat")" -ge 10000
cat "$work/stats"
awk -F= '/^peak_rss_kib=/{ok=$2>0 && $2*1024<=25000000} END{exit !ok}' "$work/stats"
