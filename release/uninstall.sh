#!/system/bin/sh
set -eu
root="${XCORE_ROOT:-/data/adb/jarvis}"
fallback_root=/data/local/jarvis
boot="${XCORE_BOOT_DIR:-/data/adb/service.d}"
[ "$(id -u)" = 0 ]
if [ "$root" = "/data/adb/jarvis" ] && [ ! -d "$root" ] && [ -d "$fallback_root" ]; then
    root="$fallback_root"
fi
rm -f "$boot/jarvis.sh"
[ -d "$root" ] || exit 0
[ ! -L "$root" ] || exit 1
[ "$(stat -c %u "$root")" = 0 ] || [ "${XCORE_ALLOW_TEST_ROOT:-0}" = 1 ] || exit 1
if [ -f "$root/termux-exemption" ]; then
    cmd deviceidle whitelist -com.termux
    rm -f "$root/termux-exemption"
fi
if [ "${1:-}" = --purge ]; then
    rm -rf "$root"
else
    rm -f "$root/current"
    rm -rf "$root"/release-*
fi
