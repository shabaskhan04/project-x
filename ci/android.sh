#!/usr/bin/env bash
set -eu
export PATH="$PATH:$HOME/.cargo/bin"
for pair in aarch64-linux-android:aarch64 armv7-linux-androideabi:arm; do
    target=${pair%:*}
    RUSTFLAGS="-C target-feature=+crt-static -C relocation-model=static -C link-arg=-static" \
        cargo ndk -t "$target" --platform 28 build --release --bin hello
    result=$(timeout 10 "qemu-${pair#*:}" "target/$target/release/hello")
    test "$result" = hello
    echo "$target passed"
done
