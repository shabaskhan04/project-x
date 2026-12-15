#!/usr/bin/env bash
# Downloads the Android NDK (command-line only, no Android Studio needed).
# Usage: bash scripts/setup-ndk.sh [r26d]
set -euo pipefail
VER="${1:-r26d}"
[[ $VER =~ ^r[0-9]+[a-z]?$ ]] || exit 2
DEST="${ANDROID_NDK_ROOT_BASE:-$HOME/android-ndk}"
mkdir -p "$DEST"
if [ -d "$DEST/android-ndk-$VER" ]; then echo "NDK $VER already present"; else
  URL="https://dl.google.com/android/repository/android-ndk-$VER-linux.zip"
  echo "Downloading $URL"
  work=$(mktemp -d "${TMPDIR:-/tmp}/ndk.XXXXXXXX")
  trap 'rm -rf -- "$work"' EXIT
  curl -q --proto '=https' --max-time 1800 --max-filesize 2147483648 -fL -o "$work/archive.zip" "$URL"
  unzip -q "$work/archive.zip" -d "$DEST"
fi
echo
echo "Add these lines to ~/.bashrc, then open a new shell:"
echo "  export ANDROID_NDK_HOME=\"$DEST/android-ndk-$VER\""
echo "  export ANDROID_NDK_ROOT=\"\$ANDROID_NDK_HOME\""
echo "(If the download URL has changed, get the Linux NDK zip from developer.android.com/ndk/downloads.)"
