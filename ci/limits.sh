#!/bin/sh
set -eu
[ "$#" -gt 0 ] || exit 2
mkdir -p target
cc -Os -Wall -Werror ci/rss.c -o target/rss
exec docker run --rm --memory=900m --memory-swap=900m --cpus=2 --read-only \
    --network=none --cap-drop=ALL --security-opt=no-new-privileges \
    --user "$(id -u):$(id -g)" --tmpfs /tmp:rw,nosuid,nodev,size=64m \
    -v "$PWD:/work:ro" -w /work debian:trixie-slim /work/target/rss "$@"
