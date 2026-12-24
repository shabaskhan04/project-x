#!/system/bin/sh
# Project X unified installer.
#
# Selects the right package from the device role and CPU ABI:
#   X Core (Primary)   -> jarvis-<version>-<arch>.tar.zst
#   X Cortex (Secondary) -> jarvis-cortex-<version>-<arch>.tar.zst
#   Optional add-on    -> jarvis-local-inference-<version>-<arch>.tar.zst
#
# Usage:
#   sh unified-install.sh [--role primary|cortex] [--with-local]
#                         [--action install|upgrade|rollback|uninstall]
#                         [--archive-dir DIR] [--version VERSION] [--dry-run]
#
# Run as root on a rooted Android device. Checksums are verified before
# extraction when SHA256SUMS is present beside the archive. Root storage and
# data are kept on upgrade. Rollback switches to the previous release.
set -eu
umask 077

SELF_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
ARCHIVE_DIR="${XCORE_ARCHIVE_DIR:-$SELF_DIR}"
VERSION="${XCORE_VERSION:-0.1.0}"
ROLE="${XCORE_ROLE:-}"
ACTION="install"
WITH_LOCAL=0
DRY_RUN=0
PRIMARY_ROOT="${XCORE_ROOT:-/data/adb/jarvis}"
CORTEX_PREFIX="${CORTEX_PREFIX:-/data/adb/jarvis-cortex}"

say() { printf '%s\n' "$*"; }
die() { printf 'unified-install: %s\n' "$*" >&2; exit 1; }

while [ "$#" -gt 0 ]; do
  case "$1" in
    --role) ROLE="${2:-}"; shift 2 ;;
    --with-local) WITH_LOCAL=1; shift ;;
    --action) ACTION="${2:-}"; shift 2 ;;
    --archive-dir) ARCHIVE_DIR="${2:-}"; shift 2 ;;
    --version) VERSION="${2:-}"; shift 2 ;;
    --primary-root) PRIMARY_ROOT="${2:-}"; shift 2 ;;
    --cortex-prefix) CORTEX_PREFIX="${2:-}"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help)
      say "Usage: sh unified-install.sh [--role primary|cortex] [--with-local] [--action install|upgrade|rollback|uninstall] [--archive-dir DIR] [--version VERSION] [--dry-run]"
      exit 0 ;;
    *) die "Unknown option: $1" ;;
  esac
done

detect_abi() {
  local abis=""
  if command -v getprop >/dev/null 2>&1; then
    abis=$(getprop ro.product.cpu.abilist 2>/dev/null || true)
  fi
  case ",$abis," in
    *,arm64-v8a,*) printf 'arm64-v8a' ; return ;;
    *,armeabi-v7a,*) printf 'armeabi-v7a' ; return ;;
  esac
  case "$(uname -m)" in
    aarch64|arm64) printf 'arm64-v8a' ;;
    armv7l|armv8l|armv7) printf 'armeabi-v7a' ;;
    *) printf 'unsupported' ;;
  esac
}

abi=$(detect_abi)
say "Detected ABI: $abi"
case "$abi" in
  arm64-v8a) ARCH="aarch64" ;;
  armeabi-v7a) ARCH="armv7" ;;
  *) die "Unsupported CPU architecture. Project X packages support ARM64 and ARMv7 only." ;;
esac

if [ -z "$ROLE" ]; then
  if [ -r /dev/tty ]; then
    say "Select the device role first:"
    say "  1) X Core - Primary"
    say "  2) X Cortex - Secondary"
    printf 'Device role (1 or 2): '
    IFS= read -r role_choice </dev/tty || true
    case "$role_choice" in
      1|primary|core|"X Core") ROLE=primary ;;
      2|secondary|cortex|"X Cortex") ROLE=cortex ;;
      *) die "Choose 1 for X Core (Primary) or 2 for X Cortex (Secondary)." ;;
    esac
  else
    die "Set --role primary or --role cortex."
  fi
fi
case "$ROLE" in
  primary|core|"X Core"|"x core") ROLE=primary ;;
  cortex|secondary|"X Cortex"|"x cortex") ROLE=cortex ;;
  *) die "Role must be primary (X Core) or cortex (X Cortex)." ;;
esac

if [ "$ROLE" = "primary" ]; then
  ARCHIVE="$ARCHIVE_DIR/jarvis-${VERSION}-${ARCH}.tar.zst"
else
  ARCHIVE="$ARCHIVE_DIR/jarvis-cortex-${VERSION}-${ARCH}.tar.zst"
fi
LOCAL_ARCHIVE="$ARCHIVE_DIR/jarvis-local-inference-${VERSION}-${ARCH}.tar.zst"

if [ "$ACTION" = "uninstall" ]; then
  if [ "$DRY_RUN" = "1" ]; then
    say "Would uninstall $ROLE from $([ "$ROLE" = primary ] && printf '%s' "$PRIMARY_ROOT" || printf '%s' "$CORTEX_PREFIX")."
    exit 0
  fi
  if [ "$(id -u)" != "0" ]; then die "Run uninstall as root."; fi
  if [ "$ROLE" = "primary" ]; then
    if [ -x "$PRIMARY_ROOT/current/uninstall.sh" ]; then
      (cd "$PRIMARY_ROOT/current" && sh uninstall.sh) || die "Primary uninstall failed."
    else
      rm -f /data/adb/service.d/jarvis.sh
      say "Removed the boot service. Personal data remains in $PRIMARY_ROOT."
    fi
  else
    sh "$SELF_DIR/cortex-android-install.sh" uninstall || die "Cortex uninstall failed."
  fi
  exit 0
fi

if [ "$ACTION" = "rollback" ]; then
  if [ "$(id -u)" != "0" ]; then die "Run rollback as root."; fi
  if [ "$ROLE" = "primary" ]; then
    [ -d "$PRIMARY_ROOT" ] || die "Primary root does not exist: $PRIMARY_ROOT"
    previous=$(ls -1dt "$PRIMARY_ROOT"/release-* 2>/dev/null | sed -n '2p' || true)
    [ -n "$previous" ] || die "No previous release is available to roll back to."
    [ -L "$PRIMARY_ROOT/current" ] || die "No current release link to update."
    old=$(readlink "$PRIMARY_ROOT/current" || true)
    [ "$previous" != "$old" ] || previous=$(ls -1dt "$PRIMARY_ROOT"/release-* 2>/dev/null | sed -n '3p' || true)
    [ -n "$previous" ] || die "No older release is available."
    if [ "$DRY_RUN" = "1" ]; then
      say "Would switch current from $old to $previous and restart the gateway."
      exit 0
    fi
    ln -s "$previous" "$PRIMARY_ROOT/next"
    mv -Tf "$PRIMARY_ROOT/next" "$PRIMARY_ROOT/current"
    say "Rolled back to $(basename "$previous"). Restart the device or run the boot script to start it."
  else
    [ -f "$CORTEX_PREFIX/cortexd.prev" ] || die "No previous cortexd backup exists."
    if [ "$DRY_RUN" = "1" ]; then
      say "Would restore $CORTEX_PREFIX/cortexd.prev as cortexd."
      exit 0
    fi
    cp -p "$CORTEX_PREFIX/cortexd" "$CORTEX_PREFIX/cortexd.failed" 2>/dev/null || true
    mv -f "$CORTEX_PREFIX/cortexd.prev" "$CORTEX_PREFIX/cortexd"
    chmod 700 "$CORTEX_PREFIX/cortexd"
    say "Rolled back cortexd. Restart the Cortex service."
  fi
  exit 0
fi

[ -f "$ARCHIVE" ] || die "Package not found: $ARCHIVE (looked in $ARCHIVE_DIR)"
if [ -f "$ARCHIVE_DIR/SHA256SUMS" ]; then
  expected=$(awk -v n="$(basename "$ARCHIVE")" '$2 == n || $2 == "dist/" n || $2 == "./" n {print $1; exit}' "$ARCHIVE_DIR/SHA256SUMS")
  [ -n "$expected" ] || die "No checksum entry for $(basename "$ARCHIVE") in $ARCHIVE_DIR/SHA256SUMS"
  actual=$(sha256sum "$ARCHIVE" | awk '{print $1}')
  [ "$expected" = "$actual" ] || die "Checksum mismatch for $(basename "$ARCHIVE")."
  say "Checksum verified for $(basename "$ARCHIVE")."
fi
if [ "$WITH_LOCAL" = "1" ]; then
  [ -f "$LOCAL_ARCHIVE" ] || die "Local inference archive not found: $LOCAL_ARCHIVE"
  if [ -f "$ARCHIVE_DIR/SHA256SUMS" ]; then
    expected=$(awk -v n="$(basename "$LOCAL_ARCHIVE")" '$2 == n || $2 == "dist/" n || $2 == "./" n {print $1; exit}' "$ARCHIVE_DIR/SHA256SUMS")
    [ -n "$expected" ] || die "No checksum entry for $(basename "$LOCAL_ARCHIVE") in $ARCHIVE_DIR/SHA256SUMS"
    actual=$(sha256sum "$LOCAL_ARCHIVE" | awk '{print $1}')
    [ "$expected" = "$actual" ] || die "Checksum mismatch for $(basename "$LOCAL_ARCHIVE")."
    say "Checksum verified for $(basename "$LOCAL_ARCHIVE")."
  fi
fi

if [ "$DRY_RUN" = "1" ]; then
  say "Would install role=$ROLE ABI=$abi archive=$ARCHIVE action=$ACTION with_local=$WITH_LOCAL"
  [ "$ROLE" = "primary" ] && say "Primary root: $PRIMARY_ROOT (data and previous releases are kept)"
  [ "$ROLE" = "cortex" ] && say "Cortex prefix: $CORTEX_PREFIX (identity and derived state are kept)"
  exit 0
fi

if [ "$(id -u)" != "0" ]; then
  die "Run as root on a rooted Android device (su). On Linux use tools/setup-wizard.sh or xcore.sh instead."
fi

work=$(mktemp -d /data/local/tmp/xcore-install.XXXXXX 2>/dev/null || mktemp -d)
trap 'rm -rf "$work"' EXIT
tar -I zstd -xf "$ARCHIVE" -C "$work" 2>/dev/null || tar --zstd -xf "$ARCHIVE" -C "$work"
[ -f "$work/ABI" ] || die "Archive has no ABI file."
[ "$(cat "$work/ABI")" = "$abi" ] || die "Archive ABI $(cat "$work/ABI") does not match device ABI $abi."
if [ -f "$work/SHA256SUMS" ]; then
  (cd "$work" && sha256sum -c SHA256SUMS >/dev/null) || die "Extracted files failed checksum verification."
  say "Extracted files verified."
fi

if [ "$ROLE" = "primary" ]; then
  [ -f "$work/install.sh" ] || die "Primary archive has no install.sh."
  if [ "$ACTION" = "upgrade" ]; then
    say "Upgrading X Core. Existing data, provider keys and previous releases are kept."
  fi
  (cd "$work" && sh install.sh) || die "Primary installation failed."
  say "X Core installed. Previous releases remain under $PRIMARY_ROOT for rollback."
  say "Run the setup wizard for first-time configuration: sh $work/setup-wizard.sh (or from this repository: bash tools/setup-wizard.sh)"
else
  say "Installing X Cortex (Device B). No cloud credentials are requested."
  if [ -f "$CORTEX_PREFIX/cortexd" ]; then
    cp -p "$CORTEX_PREFIX/cortexd" "$CORTEX_PREFIX/cortexd.prev"
  fi
  CORTEX_PREFIX="$CORTEX_PREFIX" CORTEX_BIN="$work/cortexd" sh "$work/scripts/cortex-android-install.sh" install || die "Cortex installation failed."
  if [ -f "$work/start-cortex.sh" ]; then
    install -m 700 "$work/start-cortex.sh" "$CORTEX_PREFIX/start-cortex.sh"
  fi
  say "X Cortex installed at $CORTEX_PREFIX. Run the setup wizard for role-first pairing and configuration."
fi

if [ "$WITH_LOCAL" = "1" ]; then
  addon_root="$PRIMARY_ROOT"
  [ "$ROLE" = "cortex" ] && addon_root="$CORTEX_PREFIX"
  addon_dir="$addon_root/current-addon"
  local_work="$work-local"
  mkdir -p "$local_work"
  tar -I zstd -xf "$LOCAL_ARCHIVE" -C "$local_work" 2>/dev/null || tar --zstd -xf "$LOCAL_ARCHIVE" -C "$local_work"
  if [ -f "$local_work/SHA256SUMS" ]; then
    (cd "$local_work" && sha256sum -c SHA256SUMS >/dev/null) || die "Local inference add-on failed checksum verification."
  fi
  rm -rf "$addon_dir"
  mkdir -p "$addon_dir"
  cp -R "$local_work/." "$addon_dir/"
  chmod 700 "$addon_dir"
  say "Optional local inference add-on installed at $addon_dir. It is not started by default and no model is included."
fi
say "Installation finished."
