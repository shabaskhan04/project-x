#!/usr/bin/env bash
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export TMPDIR="$work" ANDROID_NDK_ROOT_BASE="$work/dest"
curl() {
  while [[ $# -gt 0 && $1 != -o ]]; do shift; done
  [[ ${2:-} == "$TMPDIR"/ndk.*/archive.zip ]] || return 1
  [[ $(stat -c %a "$(dirname "$2")") == 700 ]] || return 1
  touch "$2"
}
unzip() { test -f "$2"; }
export -f curl unzip
if bash scripts/setup-ndk.sh '../bad'; then exit 1; fi
bash scripts/setup-ndk.sh r26d
test -z "$(find "$work" -name archive.zip)"
