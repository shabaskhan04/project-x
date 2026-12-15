#!/bin/sh
set -eu
clang="${ANDROID_NDK_HOME:?}/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android28-clang"
mkdir -p target
rustc --edition 2021 --target aarch64-linux-android --test crates/jarvis-storage/src/retrieval/dot.rs \
    -C linker="$clang" -C target-feature=+crt-static -C relocation-model=static -C link-arg=-static -o target/neon-test
timeout 15 qemu-aarch64 target/neon-test --test-threads=1
