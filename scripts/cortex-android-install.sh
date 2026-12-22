#!/usr/bin/env bash
# Install cortexd (Device B, X Cortex) on a rooted Galaxy A10 / LineageOS.
# Follows the existing jarvis install conventions: private data directory,
# mode-600 identity files, a Magisk service.d boot script, and no public
# network exposure. Run from `adb shell su` or Termux with root.
#
# This script was written for the existing device layout; it was NOT executed
# on a physical Galaxy A10 in this session. See docs/cortex/HARDWARE_CHECKLIST.md.
set -euo pipefail

PREFIX="${CORTEX_PREFIX:-/data/adb/jarvis-cortex}"
FALLBACK="/data/local/jarvis-cortex"
BIN_SRC="${CORTEX_BIN:-$(dirname "$0")/../target/aarch64-linux-android/release/cortexd}"
ADDR="${CORTEX_ADDR:-0.0.0.0:9844}"
MODE="${1:-install}"

if [ "$MODE" = "uninstall" ]; then
  rm -f /data/adb/service.d/jarvis-cortex.sh
  rm -rf "$PREFIX"
  echo "Removed jarvis Cortex service and $PREFIX (identity and databases deleted)."
  exit 0
fi

if [ "$(id -u)" != "0" ]; then
  echo "Run as root (for example: su -c 'sh $0')." >&2
  exit 1
fi
if [ ! -x "$BIN_SRC" ]; then
  echo "cortexd binary not found or not executable: $BIN_SRC" >&2
  echo "Build an aarch64 or armv7 Android binary first (see docs/cortex/UPGRADE_ROLLBACK.md)." >&2
  exit 1
fi
mkdir -p "$PREFIX" 2>/dev/null || { PREFIX="$FALLBACK"; mkdir -p "$PREFIX"; }
chmod 700 "$PREFIX"
umask 077
install -m 700 "$BIN_SRC" "$PREFIX/cortexd"
# Configuration is read from the environment by the boot script only.
if [ ! -f "$PREFIX/cortex.env" ]; then
  cat > "$PREFIX/cortex.env" <<ENV
# Private Cortex environment. Mode 600. Keep secrets out of this file.
CORTEX_HOME=$PREFIX
CORTEX_ADDR=$ADDR
ENV
  chmod 600 "$PREFIX/cortex.env"
fi
# Pairing identity (node.der, key.der, peer.der) is generated on a trusted host
# with OpenSSL exactly as docs/stage-11.md describes and copied here mode 600.
mkdir -p "$PREFIX/state"
chmod 700 "$PREFIX/state"
cat > /data/adb/service.d/jarvis-cortex.sh <<SVC
#!/system/bin/sh
# Start X Cortex (Device B) after boot, once the network is available.
# Runs in the private Cortex directory; only the paired primary can connect.
(
  umask 077
  until [ "\$(getprop sys.boot_completed)" = "1" ]; do sleep 5; done
  sleep 20
  cd "$PREFIX"
  . "$PREFIX/cortex.env"
  exec "$PREFIX/cortexd" extension --db "$PREFIX/state/cortex.db" --graph "$PREFIX/state/graph.db" --main "$PREFIX/state/main.db" "$CORTEX_ADDR" >> "$PREFIX/state/cortex.log" 2>&1
) &
SVC
chmod 700 /data/adb/service.d/jarvis-cortex.sh
echo "Installed cortexd to $PREFIX"
echo "Boot service: /data/adb/service.d/jarvis-cortex.sh"
echo "Next: copy node.der, key.der and (after pairing) peer.der with mode 600 into $PREFIX."
echo "Note: cortexd needs --main only for workflow memory steps on Device B; the canonical primary database stays on Device A."
