#!/usr/bin/env bash
# Run the installer in ARM BusyBox under QEMU with an isolated fake Android tree.
set -euo pipefail
repo=$PWD
for cpu in aarch64 arm; do
  abi=arm64-v8a
  if [[ $cpu == arm ]]; then abi=armeabi-v7a; fi
  tmp=$(mktemp -d "$repo/target/installer.XXXXXXXX")
  trap 'rm -rf "$tmp"' EXIT
  (
    cd "$tmp"
    mkdir bin package
    export PATH="$tmp/bin:$PATH"
    printf '#!/bin/sh\necho 0\n' >bin/id
    printf '#!/bin/sh\necho %s\n' "$abi" >bin/getprop
    chmod +x bin/*
    cd package
    cp -R "$repo/release/." .
    cp "$repo/tools/probe.sh" .
    cp "$repo/target/release/jarvis" jarvis-cli
    cp "$repo/target/release/jarvisd" .
    sed -i '1s@/system/bin/sh@/bin/sh@' jarvis
    sed -i "s@/data/@$tmp/data/@g" install.sh uninstall.sh boot.sh
    sed -i 's/stat -c %u "$root"/echo 0/' install.sh uninstall.sh
    printf '#!/bin/sh\nexit 0\n' >watchdog.sh
    run() { timeout 60 "qemu-$cpu" "$repo/target/busybox-$cpu" sh "$@"; }
    manifest() { sha256sum ABI *.sh jarvis jarvis-cli jarvisd services.toml >SHA256SUMS; }
    echo wrong >ABI
    manifest
    if run install.sh; then exit 1; fi
    echo "$abi" >ABI
    if run install.sh; then exit 1; fi
    manifest
    root="$tmp/data/adb/jarvis"
    export JARVIS_PORT=0
    run install.sh </dev/null
    test -x "$tmp/data/adb/service.d/jarvis.sh"
    run install.sh </dev/null
    test "$(find "$root" -type d -name 'release-*' | wc -l)" = 1
    run uninstall.sh
    test -e "$root/jarvis.db"
    run uninstall.sh --purge
    test ! -e "$root"
  )
  rm -rf "$tmp"
done
