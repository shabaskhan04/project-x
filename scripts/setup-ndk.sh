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
NDK_HOME="$DEST/android-ndk-$VER"
# Save the exports once for a normal setup. ci/ndk-test.sh sets
# ANDROID_NDK_ROOT_BASE, so it never touches the user's shell files.
if [ -z "${ANDROID_NDK_ROOT_BASE:-}" ] && ! grep -qF '# >>> Project-X Android NDK >>>' "$HOME/.bashrc" 2>/dev/null; then
  printf '\n# >>> Project-X Android NDK >>>\nexport ANDROID_NDK_HOME="%s"\nexport ANDROID_NDK_ROOT="$ANDROID_NDK_HOME"\n# <<< Project-X Android NDK <<<\n' "$NDK_HOME" >> "$HOME/.bashrc"
  echo "Saved ANDROID_NDK_HOME in $HOME/.bashrc"
fi
echo
echo "Android NDK ready: $NDK_HOME"
echo "Open a new shell, or run these lines in this one:"
echo "  export ANDROID_NDK_HOME=\"$NDK_HOME\""
echo "  export ANDROID_NDK_ROOT=\"\$ANDROID_NDK_HOME\""
echo "(If the download URL has changed, get the Linux NDK zip from developer.android.com/ndk/downloads.)"
