#!/bin/sh
set -eu
mkdir -p target
for arch in arm64 arm/v7; do
    case $arch in arm64) cpu=aarch64;; *) cpu=arm;; esac
    id=$(docker create --platform "linux/$arch" busybox:1.37.0-musl)
    docker cp "$id:/bin/busybox" "target/busybox-$cpu"
    docker rm "$id" >/dev/null
    ci/probe-test.sh timeout 60 "qemu-$cpu" "target/busybox-$cpu" sh tools/probe.sh
done
