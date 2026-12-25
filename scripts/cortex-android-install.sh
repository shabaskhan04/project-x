#!/system/bin/sh
# Install cortexd (Device B, X Cortex) on a rooted Galaxy A10 / LineageOS.
# Follows the existing jarvis install conventions: private data directory,
# mode-600 identity files, a Magisk service.d boot script, and no public
# network exposure. Run from `adb shell su` or Termux with root.
#
# POSIX sh only, so it runs with Android /system/bin/sh (mksh).
# This script was written for the existing device layout; it was NOT executed
# on a physical Galaxy A10 in this session. See docs/cortex/HARDWARE_CHECKLIST.md.
set -eu
umask 077

PREFIX="${CORTEX_PREFIX:-/data/adb/jarvis-cortex}"
FALLBACK="/data/local/jarvis-cortex"
BIN_SRC="${CORTEX_BIN:-$(dirname "$0")/../target/aarch64-linux-android/release/cortexd}"
ADDR="${CORTEX_ADDR:-0.0.0.0:9844}"
MODE="${1:-install}"
BOOT_DIR="${CORTEX_BOOT_DIR:-/data/adb/service.d}"
SELF_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
PKG_DIR="${CORTEX_PKG_DIR:-$(CDPATH= cd -- "$SELF_DIR/.." && pwd)}"

if [ "$MODE" = "uninstall" ]; then
  if [ "$(id -u)" != "0" ]; then
    echo "Run as root (for example: su -c 'sh $0')." >&2
    exit 1
  fi
  rm -f "$BOOT_DIR/jarvis-cortex.sh"
  rm -rf "$PREFIX"
  echo "Removed jarvis Cortex service and $PREFIX (identity and databases deleted)."
  exit 0
fi

if [ "$(id -u)" != "0" ]; then
  echo "Run as root (for example: su -c 'sh $0')." >&2
  exit 1
fi
for tool in mkdir chmod cp mv rm cat stat; do
  command -v "$tool" >/dev/null 2>&1 || { echo "Required command not found: $tool" >&2; exit 1; }
done
if [ ! -f "$BIN_SRC" ] || [ ! -x "$BIN_SRC" ]; then
  echo "cortexd binary not found or not executable: $BIN_SRC" >&2
  echo "Build an aarch64 or armv7 Android binary first (see docs/cortex/UPGRADE_ROLLBACK.md)." >&2
  exit 1
fi
if ! mkdir -p "$PREFIX" 2>/dev/null; then
  [ "$PREFIX" = "/data/adb/jarvis-cortex" ] || { echo "Cannot create prefix: $PREFIX" >&2; exit 1; }
  PREFIX="$FALLBACK"
  mkdir -p "$PREFIX"
fi
if [ -L "$PREFIX" ] || { [ "$(stat -c %u "$PREFIX")" != 0 ] && [ "${CORTEX_ALLOW_TEST_ROOT:-0}" != 1 ]; }; then
  echo "Refusing to use prefix not owned by root: $PREFIX" >&2
  exit 1
fi
chmod 700 "$PREFIX"
mkdir -p "$BOOT_DIR"

# Keep the previous binary for rollback when replacing an existing install.
if [ -f "$PREFIX/cortexd" ]; then
  cp -p "$PREFIX/cortexd" "$PREFIX/cortexd.prev"
fi
cp "$BIN_SRC" "$PREFIX/cortexd.tmp"
chmod 700 "$PREFIX/cortexd.tmp"
mv -f "$PREFIX/cortexd.tmp" "$PREFIX/cortexd"

# Retain the role-first setup wizard and its re-run helpers in the prefix so
# they stay accessible after installation (no source checkout needed).
if [ -f "$PKG_DIR/setup-wizard.sh" ]; then
  cp "$PKG_DIR/setup-wizard.sh" "$PREFIX/setup-wizard.sh"
  chmod 700 "$PREFIX/setup-wizard.sh"
fi
if [ -f "$PKG_DIR/start-cortex.sh" ]; then
  cp "$PKG_DIR/start-cortex.sh" "$PREFIX/start-cortex.sh"
  chmod 700 "$PREFIX/start-cortex.sh"
fi
if [ -f "$PKG_DIR/scripts/cortex-android-install.sh" ]; then
  mkdir -p "$PREFIX/scripts"
  chmod 700 "$PREFIX/scripts"
  cp "$PKG_DIR/scripts/cortex-android-install.sh" "$PREFIX/scripts/cortex-android-install.sh"
  chmod 700 "$PREFIX/scripts/cortex-android-install.sh"
fi

# Configuration is read from the environment by the boot script only.
if [ ! -f "$PREFIX/cortex.env" ]; then
  {
    printf '# Private Cortex environment. Mode 600. Keep secrets out of this file.\n'
    printf 'CORTEX_HOME=%s\n' "'$PREFIX'"
    printf 'CORTEX_ADDR=%s\n' "'$ADDR'"
  } > "$PREFIX/cortex.env.tmp"
  chmod 600 "$PREFIX/cortex.env.tmp"
  mv -f "$PREFIX/cortex.env.tmp" "$PREFIX/cortex.env"
fi
# Pairing identity (node.der, key.der, peer.der) is generated on a trusted host
# with OpenSSL exactly as docs/stage-11.md describes and copied here mode 600.
mkdir -p "$PREFIX/state"
chmod 700 "$PREFIX/state"
{
  printf '#!/system/bin/sh\n'
  printf '# Start X Cortex (Device B) after boot, once the network is available.\n'
  printf '# Runs in the private Cortex directory; only the paired primary can connect.\n'
  printf '(\n'
  printf '  umask 077\n'
  printf '  until [ "$(getprop sys.boot_completed)" = "1" ]; do sleep 5; done\n'
  printf '  sleep 20\n'
  printf '  cd "%s"\n' "$PREFIX"
  printf '  . "%s/cortex.env"\n' "$PREFIX"
  printf '  exec "%s/cortexd" extension --db "%s/state/cortex.db" --graph "%s/state/graph.db" --main "%s/state/main.db" "$CORTEX_ADDR" >> "%s/state/cortex.log" 2>&1\n' "$PREFIX" "$PREFIX" "$PREFIX" "$PREFIX" "$PREFIX"
  printf ') &\n'
} > "$BOOT_DIR/jarvis-cortex.sh.tmp"
chmod 700 "$BOOT_DIR/jarvis-cortex.sh.tmp"
mv -f "$BOOT_DIR/jarvis-cortex.sh.tmp" "$BOOT_DIR/jarvis-cortex.sh"
echo "Installed cortexd to $PREFIX"
echo "Boot service: $BOOT_DIR/jarvis-cortex.sh"
echo "Setup wizard: $PREFIX/setup-wizard.sh"
echo "Next: copy node.der, key.der and (after pairing) peer.der with mode 600 into $PREFIX."
echo "Note: cortexd needs --main only for workflow memory steps on Device B; the canonical primary database stays on Device A."
