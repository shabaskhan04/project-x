#!/system/bin/sh
set -eu
umask 077
root="${XCORE_ROOT:-/data/adb/jarvis}"
fallback_root=/data/local/jarvis
boot="${XCORE_BOOT_DIR:-/data/adb/service.d}"
[ "$(id -u)" = 0 ] || { echo 'Run via su from adb or Termux'; exit 1; }
for tool in sha256sum getprop mkdir chmod mktemp cp mv rm ln sed stat sleep kill awk cut timeout; do
    command -v "$tool" >/dev/null 2>&1 || { echo "Required command not found: $tool"; exit 1; }
done
sha256sum -c SHA256SUMS >/dev/null
abis=$(getprop ro.product.cpu.abilist)
case ",$abis," in
    *,arm64-v8a,*) abi=arm64-v8a ;;
    *,armeabi-v7a,*) abi=armeabi-v7a ;;
    *) exit 1 ;;
esac
[ "$abi" = "$(cat ABI)" ] || { echo "Extract the $abi package"; exit 1; }
if ! mkdir -p "$root" 2>/dev/null; then
    [ "$root" = "/data/adb/jarvis" ] || { echo "Cannot create root: $root"; exit 1; }
    root="$fallback_root"
    mkdir -p "$root"
fi
mkdir -p "$boot"
check_owned() {
    [ ! -L "$1" ] && { [ "$(stat -c %u "$1")" = 0 ] || [ "${XCORE_ALLOW_TEST_ROOT:-0}" = 1 ]; }
}
check_owned "$root" || exit 1
chmod 700 "$root"
mkdir "$root/install.lock"
trap 'rmdir "$root/install.lock"' EXIT
dest="$root/release-$(sha256sum SHA256SUMS | cut -c1-24)"
if [ ! -d "$dest" ]; then
    stage=$(mktemp -d "$root/stage.XXXXXXXX")
    cp -R . "$stage/"
    mv "$stage" "$dest"
fi
(cd "$dest" && sha256sum -c SHA256SUMS >/dev/null)
cd "$root"
[ -f services.toml ] || cp "$dest/services.toml" .
"$dest/jarvisd" services.toml test-heartbeat &
pid=$!
sleep 2
kill "$pid"
wait "$pid" || :
test -s test-heartbeat
rm -f test-heartbeat
(
    server=
    cleanup() {
        if [ -n "$server" ]; then kill "$server" 2>/dev/null || :; fi
    }
    trap cleanup EXIT
    if ! timeout 10 "$dest/jarvis" status >/dev/null 2>&1; then
        "$dest/jarvis" serve >/dev/null 2>&1 &
        server=$!
        sleep 2
        kill -0 "$server"
    fi
    "$dest/jarvis" selftest
    "$dest/jarvis" doctor
)
# Install the new release as current. Remove the old symlink first so this
# works with Android toybox mv (which does not reliably support -T).
rm -f "$root/current"
ln -s "$dest" "$root/current"
sed "s|/data/adb/jarvis|$root|" current/boot.sh > "$boot/jarvis.sh.new"
chmod 700 "$boot/jarvis.sh.new"
mv -f "$boot/jarvis.sh.new" "$boot/jarvis.sh"
if [ "${1:-}" = --termux-battery ] && ! cmd deviceidle whitelist | grep -q ",com.termux,"; then
    timeout 10 cmd deviceidle whitelist +com.termux
    touch termux-exemption
fi
echo 'Installed. Reboot to start services.'
