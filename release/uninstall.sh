#!/system/bin/sh
set -eu
[ "$(id -u)" = 0 ]
root=/data/adb/jarvis
[ -d "$root" ] || root=/data/local/jarvis
rm -f /data/adb/service.d/jarvis.sh
[ -d "$root" ] || exit 0
[ ! -L "$root" ] && [ "$(stat -c %u "$root")" = 0 ] || exit 1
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
