#!/bin/sh
# Actual installation tests for tools/unified-install.sh in isolated temporary
# roots. Uses fixture packages (the real installer, wizard, boot and uninstall
# scripts plus stub gateway/cortex binaries) for both roles and both ABIs.
#
# Covers: install, configuration through the retained setup wizard, upgrade,
# rollback, restart through the generated boot scripts, uninstall, checksum
# mismatch fail-closed, invalid role, missing archive and ABI selection.
# No dry-run is used for the lifecycle tests.
set -eu
cd "$(dirname "$0")/.."
here=$(pwd)
tmp=$(mktemp -d)
cleanup() {
  if [ -d "$tmp/boot" ]; then
    for f in "$tmp"/*.pid; do
      [ -f "$f" ] && kill -9 "$(cat "$f" 2>/dev/null)" 2>/dev/null || true
    done
  fi
  rm -rf "$tmp"
}
trap cleanup EXIT
archives="$tmp/archives"
mkdir -p "$archives" "$tmp/bin"

# --- Host stubs for Android tools ------------------------------------------
cat > "$tmp/bin/getprop" <<'SH'
#!/bin/sh
case "${1:-}" in
  ro.product.cpu.abilist) printf '%s\n' "${STUB_ABI:-arm64-v8a}" ;;
  ro.product.model) echo A10 ;;
  ro.build.version.release) echo 11 ;;
  ro.build.version.sdk) echo 30 ;;
  sys.boot_completed) echo 1 ;;
  *) echo unknown ;;
esac
SH
cat > "$tmp/bin/uname" <<'SH'
#!/bin/sh
case "${1:-}" in
  -m) printf '%s\n' "${STUB_MACHINE:-aarch64}" ;;
  -s) echo Linux ;;
  *) echo Linux ;;
esac
SH
printf '#!/bin/sh\necho 0\n' > "$tmp/bin/id"
# Short delay so generated loops and waits finish quickly in tests while
# background stubs still have time to start before an installer kill.
printf '#!/bin/sh\n/bin/sleep 0.3\n' > "$tmp/bin/sleep"
# Provider model discovery endpoint used by the setup wizard.
cat > "$tmp/bin/curl" <<'SH'
#!/bin/sh
out=""
prev=""
for a in "$@"; do
  [ "$prev" = "-o" ] && out="$a"
  prev="$a"
done
case "$*" in
  *generate_204*) exit 0 ;;
esac
[ -n "$out" ] && printf '{"data":[{"id":"fixture-model"},{"id":"fixture-model-2"}]}' > "$out"
printf '200'
exit 0
SH
chmod +x "$tmp/bin/"*

# --- Fixture packages -------------------------------------------------------
make_primary_pkg() {
  pkg=$1 version=$2 abi=$3 arch=$4
  rm -rf "$pkg"
  mkdir -p "$pkg"
  cp release/install.sh release/uninstall.sh release/boot.sh release/services.toml "$pkg/"
  cp tools/setup-wizard.sh tools/unified-install.sh "$pkg/"
  printf '%s\n' "$abi" > "$pkg/ABI"
  cat > "$pkg/watchdog.sh" <<'SH'
#!/bin/sh
exit 0
SH
  cat > "$pkg/jarvisd" <<'SH'
#!/bin/sh
printf '1\n' > test-heartbeat
while :; do /bin/sleep 1; done
SH
  cat > "$pkg/jarvis" <<SH
#!/bin/sh
FIXTURE_VERSION="$version"
cmd="\${1:-}"
case "\$cmd" in
  status) [ -f jarvis.sock ] && exit 0 || exit 1 ;;
  serve)
    : > jarvis.sock
    printf '%s\n' "\$FIXTURE_VERSION" > served-version
    echo start >> served-starts
    trap 'rm -f jarvis.sock; exit 0' TERM INT
    while :; do /bin/sleep 1; done ;;
  doctor) printf '{"status":"ready","fixture":"%s"}\n' "\$FIXTURE_VERSION" ;;
  selftest) printf '{"ok":true}\n' ;;
  providers)
    [ "\${2:-}" = add ] || exit 1
    cat > providers.stdin
    printf '%s\n' "\$@" > providers.args
    printf '{"ok":true}\n' ;;
  routing)
    printf '%s\n' "\$@" > routing.args
    printf '{"ok":true}\n' ;;
  cloud) printf '{"ok":true}\n' ;;
  verify-cloud) printf '{"ok":true,"fixture":"%s"}\n' "\$FIXTURE_VERSION" ;;
  *) printf '{"ok":true}\n' ;;
esac
exit 0
SH
  chmod +x "$pkg/jarvisd" "$pkg/jarvis" "$pkg/watchdog.sh"
  (cd "$pkg" && find . -type f ! -name SHA256SUMS | sed 's|^\./||' | sort | xargs sha256sum > SHA256SUMS)
  tar --sort=name --mtime=@0 --owner=0 --group=0 -I "zstd -T1" -cf "$archives/jarvis-$version-$arch.tar.zst" -C "$pkg" .
}

make_cortex_pkg() {
  pkg=$1 version=$2 abi=$3 arch=$4
  rm -rf "$pkg"
  mkdir -p "$pkg/scripts"
  cp tools/setup-wizard.sh tools/unified-install.sh "$pkg/"
  cp scripts/cortex-android-install.sh "$pkg/scripts/"
  printf '%s\n' "$abi" > "$pkg/ABI"
  cat > "$pkg/start-cortex.sh" <<'SH'
#!/bin/sh
exit 0
SH
  cat > "$pkg/cortexd" <<SH
#!/bin/sh
FIXTURE_VERSION="$version"
cmd="\${1:-}"
case "\$cmd" in
  version) printf '%s\n' "\$FIXTURE_VERSION" ;;
  nodes) printf '{"ok":true}\n' ;;
  extension)
    printf '%s %s\n' "\$FIXTURE_VERSION" "\$\$" >> extension.log
    echo "\$\$" > extension.pid
    trap 'exit 0' TERM INT
    while :; do /bin/sleep 1; done ;;
  *) printf '{"ok":true}\n' ;;
esac
exit 0
SH
  cat > "$pkg/cortex-bench" <<'SH'
#!/bin/sh
exit 0
SH
  chmod +x "$pkg/start-cortex.sh" "$pkg/cortexd" "$pkg/cortex-bench" "$pkg/scripts/cortex-android-install.sh"
  (cd "$pkg" && find . -type f ! -name SHA256SUMS | sed 's|^\./||' | sort | xargs sha256sum > SHA256SUMS)
  tar --sort=name --mtime=@0 --owner=0 --group=0 -I "zstd -T1" -cf "$archives/jarvis-cortex-$version-$arch.tar.zst" -C "$pkg" .
}

make_primary_pkg "$tmp/pkg-p1" 0.1.0 arm64-v8a aarch64
make_primary_pkg "$tmp/pkg-p2" 0.2.0 arm64-v8a aarch64
make_primary_pkg "$tmp/pkg-p1v7" 0.1.0 armeabi-v7a armv7
make_cortex_pkg "$tmp/pkg-c1" 0.1.0 arm64-v8a aarch64
make_cortex_pkg "$tmp/pkg-c2" 0.2.0 arm64-v8a aarch64
make_cortex_pkg "$tmp/pkg-c1v7" 0.1.0 armeabi-v7a armv7
(cd "$archives" && sha256sum jarvis-*.tar.zst > SHA256SUMS)

run_installer() {
  abi=$1 machine=$2
  shift 2
  env PATH="$tmp/bin:$PATH" STUB_ABI="$abi" STUB_MACHINE="$machine" \
    XCORE_ALLOW_TEST_ROOT=1 CORTEX_ALLOW_TEST_ROOT=1 \
    sh "$here/tools/unified-install.sh" --archive-dir "$archives" "$@"
}

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

wait_for() {
  what=$1; shift
  i=0
  while [ "$i" -lt 100 ]; do
    if eval "$1"; then return 0; fi
    /bin/sleep 0.1
    i=$((i + 1))
  done
  fail "timed out waiting for $what"
}

# ===========================================================================
# Primary (X Core) lifecycle
# ===========================================================================
root="$tmp/root"
boot="$tmp/boot"

run_installer arm64-v8a aarch64 --role primary --primary-root "$root" --boot-dir "$boot" >"$tmp/install-p1.log" 2>&1 \
  || { cat "$tmp/install-p1.log"; fail "primary install failed"; }
[ -L "$root/current" ] || fail "primary current symlink missing"
[ -x "$root/current/setup-wizard.sh" ] || fail "primary setup wizard not retained and executable"
[ -x "$root/current/install.sh" ] || fail "primary install.sh missing in release"
[ -f "$boot/jarvis.sh" ] || fail "primary boot service missing"
[ "$(stat -c %a "$boot/jarvis.sh")" = "700" ] || fail "primary boot service mode is not 700"
grep -q "sh $root/current/setup-wizard.sh" "$tmp/install-p1.log" || fail "installer did not print permanent wizard path"
! grep -q "xcore-install" "$tmp/install-p1.log" || fail "installer prints temporary wizard path"
grep -q '0.1.0' "$root/current/jarvis" || fail "primary v1 not installed"
sh -n "$root/current/setup-wizard.sh" || fail "installed primary wizard is not valid sh"

# Configuration through the installed wizard (pty input, no source checkout).
printf '\n\n\n\n\n1\nfixture-key\n1\n\n\n\n\n\n' | script -qec "env PATH=\"$tmp/bin:$PATH\" STUB_ABI=arm64-v8a STUB_MACHINE=aarch64 XCORE_ROLE=1 XCORE_ALLOW_TEST_ROOT=1 sh '$root/current/setup-wizard.sh'" /dev/null >"$tmp/wizard-p.log" 2>&1 \
  || { cat "$tmp/wizard-p.log"; fail "primary wizard configuration failed"; }
[ -f "$root/wizard.env" ] || fail "primary wizard profile not written"
[ "$(stat -c %a "$root/wizard.env")" = "600" ] || fail "primary wizard profile mode is not 600"
grep -q "XCORE_OWNER_NAME=" "$root/wizard.env" || fail "owner profile missing"
grep -qx 'providers' "$root/providers.args" || fail "provider was not configured through the installed gateway"
grep -qx 'add' "$root/providers.args" || fail "providers add was not called"
grep -qx 'groq' "$root/providers.args" || fail "provider kind not passed"
grep -qx 'fixture-model' "$root/providers.args" || fail "discovered model not passed"
grep -qx 'fixture-key' "$root/providers.stdin" || fail "provider key not passed on stdin"
grep -qx 'routing' "$root/routing.args" || fail "routing was not configured"
grep -qx 'automatic' "$root/routing.args" || fail "routing mode not configured"
[ ! -f "$root/jarvis.sock" ] || fail "temporary setup gateway was not stopped"
! grep -qi "xcore.sh is not present" "$tmp/wizard-p.log" || fail "packaged wizard still requires xcore.sh"

# Upgrade keeps data and previous release, and retains the wizard.
printf 'keep-me\n' > "$root/jarvis.db"
run_installer arm64-v8a aarch64 --role primary --action upgrade --version 0.2.0 --primary-root "$root" --boot-dir "$boot" >"$tmp/upgrade-p.log" 2>&1 \
  || { cat "$tmp/upgrade-p.log"; fail "primary upgrade failed"; }
grep -q '0.2.0' "$root/current/jarvis" || fail "primary v2 not current after upgrade"
[ "$(ls -d "$root"/release-* | wc -l)" = "2" ] || fail "primary previous release not kept"
[ "$(cat "$root/jarvis.db")" = "keep-me" ] || fail "primary data lost on upgrade"
[ -x "$root/current/setup-wizard.sh" ] || fail "primary wizard lost on upgrade"
grep -q "sh $root/current/setup-wizard.sh" "$tmp/upgrade-p.log" || fail "upgrade did not print permanent wizard path"

# Restart through the generated boot service.
PATH="$tmp/bin:$PATH" STUB_ABI=arm64-v8a STUB_MACHINE=aarch64 setsid sh "$boot/jarvis.sh" >/dev/null 2>&1 &
bootpid=$!
wait_for "primary boot service" "[ -f '$root/served-version' ] && [ \"\$(cat '$root/served-version')\" = '0.2.0' ]"
kill -TERM "-$bootpid" 2>/dev/null || true
/bin/sleep 1.2
rm -f "$root/jarvis.sock"
[ "$(wc -l < "$root/served-starts")" -ge 1 ] || fail "primary boot service did not start the gateway"

# Rollback switches to the previous release; restart again runs the old version.
run_installer arm64-v8a aarch64 --role primary --action rollback --primary-root "$root" --boot-dir "$boot" >"$tmp/rollback-p.log" 2>&1 \
  || { cat "$tmp/rollback-p.log"; fail "primary rollback failed"; }
grep -q '0.1.0' "$root/current/jarvis" || fail "primary rollback did not restore v1"
[ "$(cat "$root/jarvis.db")" = "keep-me" ] || fail "primary data lost on rollback"
[ -x "$root/current/setup-wizard.sh" ] || fail "primary wizard lost on rollback"
starts_before=$(wc -l < "$root/served-starts")
PATH="$tmp/bin:$PATH" STUB_ABI=arm64-v8a STUB_MACHINE=aarch64 setsid sh "$boot/jarvis.sh" >/dev/null 2>&1 &
bootpid=$!
wait_for "primary boot service after rollback" "[ -f '$root/served-version' ] && [ \"\$(cat '$root/served-version')\" = '0.1.0' ]"
kill -TERM "-$bootpid" 2>/dev/null || true
/bin/sleep 1.2
rm -f "$root/jarvis.sock"
[ "$(wc -l < "$root/served-starts")" -gt "$starts_before" ] || fail "primary restart after rollback did not start the gateway"

# Uninstall removes the service and release links, keeps personal data.
run_installer arm64-v8a aarch64 --role primary --action uninstall --primary-root "$root" --boot-dir "$boot" >"$tmp/uninstall-p.log" 2>&1 \
  || { cat "$tmp/uninstall-p.log"; fail "primary uninstall failed"; }
[ ! -e "$boot/jarvis.sh" ] || fail "primary uninstall left the boot service"
[ ! -e "$root/current" ] || fail "primary uninstall left the current link"
[ "$(ls -d "$root"/release-* 2>/dev/null | wc -l)" = "0" ] || fail "primary uninstall left release directories"
[ "$(cat "$root/jarvis.db")" = "keep-me" ] || fail "primary uninstall deleted personal data"

# ===========================================================================
# Cortex (X Cortex) lifecycle
# ===========================================================================
cprefix="$tmp/cortex"
cboot="$tmp/cboot"

run_installer arm64-v8a aarch64 --role cortex --cortex-prefix "$cprefix" --boot-dir "$cboot" >"$tmp/install-c1.log" 2>&1 \
  || { cat "$tmp/install-c1.log"; fail "cortex install failed"; }
[ -x "$cprefix/cortexd" ] || fail "cortexd not installed"
grep -q '0.1.0' "$cprefix/cortexd" || fail "cortex v1 not installed"
[ -f "$cprefix/cortex.env" ] || fail "cortex.env missing"
[ "$(stat -c %a "$cprefix/cortex.env")" = "600" ] || fail "cortex.env mode is not 600"
[ "$(stat -c %a "$cprefix")" = "700" ] || fail "cortex prefix mode is not 700"
[ "$(stat -c %a "$cprefix/state")" = "700" ] || fail "cortex state mode is not 700"
[ -x "$cprefix/setup-wizard.sh" ] || fail "cortex setup wizard not retained and executable"
[ -x "$cprefix/start-cortex.sh" ] || fail "cortex start script not retained"
[ -x "$cprefix/scripts/cortex-android-install.sh" ] || fail "cortex install script not retained"
[ -f "$cboot/jarvis-cortex.sh" ] || fail "cortex boot service missing"
[ "$(stat -c %a "$cboot/jarvis-cortex.sh")" = "700" ] || fail "cortex boot service mode is not 700"
grep -q "sh $cprefix/setup-wizard.sh" "$tmp/install-c1.log" || fail "cortex install did not print permanent wizard path"
! grep -q "xcore-install" "$tmp/install-c1.log" || fail "cortex install prints temporary wizard path"
sh -n "$cprefix/setup-wizard.sh" || fail "installed cortex wizard is not valid sh"

# Configure Cortex through the retained wizard. No cloud credentials requested.
printf '\n100.64.0.5:9844\n\n\n\n\n\n\n\n\n\n' | script -qec "env PATH=\"$tmp/bin:$PATH\" STUB_ABI=arm64-v8a STUB_MACHINE=aarch64 XCORE_ROLE=2 sh '$cprefix/setup-wizard.sh'" /dev/null >"$tmp/wizard-c.log" 2>&1 \
  || { cat "$tmp/wizard-c.log"; fail "cortex wizard configuration failed"; }
grep -q "CORTEX_INFERENCE_PEER=100.64.0.5:9844" "$cprefix/cortex.env" || fail "cortex wizard did not write primary address"
grep -q "CORTEX_DB='$cprefix/state/cortex.db'" "$cprefix/cortex.env" || fail "cortex wizard did not use installed prefix"
grep -q "CORTEX_AGENT_MODE=cloud" "$cprefix/cortex.env" || fail "cortex agent mode missing"
[ "$(stat -c %a "$cprefix/cortex.env")" = "600" ] || fail "cortex wizard env mode is not 600"
[ -f "$cprefix/state/node.der" ] && [ -f "$cprefix/state/key.der" ] || fail "cortex identity not generated"
[ "$(stat -c %a "$cprefix/state/key.der")" = "600" ] || fail "cortex identity key mode is not 600"
[ -x "$cprefix/setup-wizard.sh" ] || fail "cortex wizard lost during configuration"

# Upgrade keeps identity/state, backs up the previous binary and keeps wizard.
printf 'derived-state\n' > "$cprefix/state/cortex.db"
run_installer arm64-v8a aarch64 --role cortex --action upgrade --version 0.2.0 --cortex-prefix "$cprefix" --boot-dir "$cboot" >"$tmp/upgrade-c.log" 2>&1 \
  || { cat "$tmp/upgrade-c.log"; fail "cortex upgrade failed"; }
[ "$("$cprefix/cortexd" version)" = "0.2.0" ] || fail "cortex v2 not installed"
[ -f "$cprefix/cortexd.prev" ] && [ "$("$cprefix/cortexd.prev" version)" = "0.1.0" ] || fail "cortex previous binary not kept"
[ "$(cat "$cprefix/state/cortex.db")" = "derived-state" ] || fail "cortex state lost on upgrade"
grep -q "CORTEX_INFERENCE_PEER=100.64.0.5:9844" "$cprefix/cortex.env" || fail "cortex env lost on upgrade"
[ -x "$cprefix/setup-wizard.sh" ] || fail "cortex wizard lost on upgrade"

# Restart through the generated boot service.
PATH="$tmp/bin:$PATH" STUB_ABI=arm64-v8a STUB_MACHINE=aarch64 sh "$cboot/jarvis-cortex.sh" >/dev/null 2>&1 || fail "cortex boot service script failed"
wait_for "cortex first start" "[ -s '$cprefix/extension.log' ]"
grep -q '^0.2.0 ' "$cprefix/extension.log" || fail "cortex boot service did not start v2"
paid=$(cat "$cprefix/extension.pid")
kill -TERM "$paid" 2>/dev/null || true
/bin/sleep 1.2
PATH="$tmp/bin:$PATH" STUB_ABI=arm64-v8a STUB_MACHINE=aarch64 sh "$cboot/jarvis-cortex.sh" >/dev/null 2>&1 || fail "cortex boot service script failed on restart"
wait_for "cortex restart" "[ \"\$(wc -l < '$cprefix/extension.log')\" -ge 2 ]"
paid=$(cat "$cprefix/extension.pid")
kill -TERM "$paid" 2>/dev/null || true

# Rollback restores cortexd.prev.
run_installer arm64-v8a aarch64 --role cortex --action rollback --cortex-prefix "$cprefix" --boot-dir "$cboot" >"$tmp/rollback-c.log" 2>&1 \
  || { cat "$tmp/rollback-c.log"; fail "cortex rollback failed"; }
[ "$("$cprefix/cortexd" version)" = "0.1.0" ] || fail "cortex rollback did not restore v1"
[ "$(cat "$cprefix/state/cortex.db")" = "derived-state" ] || fail "cortex state lost on rollback"
[ -x "$cprefix/setup-wizard.sh" ] || fail "cortex wizard lost on rollback"

# Uninstall removes the prefix and boot service.
run_installer arm64-v8a aarch64 --role cortex --action uninstall --cortex-prefix "$cprefix" --boot-dir "$cboot" >"$tmp/uninstall-c.log" 2>&1 \
  || { cat "$tmp/uninstall-c.log"; fail "cortex uninstall failed"; }
[ ! -e "$cprefix" ] || fail "cortex uninstall left the prefix"
[ ! -e "$cboot/jarvis-cortex.sh" ] || fail "cortex uninstall left the boot service"

# ===========================================================================
# ARMv7 actual install/uninstall smoke for both roles
# ===========================================================================
root7="$tmp/root7"
boot7="$tmp/boot7"
run_installer armeabi-v7a armv7l --role primary --primary-root "$root7" --boot-dir "$boot7" >"$tmp/install-p7.log" 2>&1 \
  || { cat "$tmp/install-p7.log"; fail "primary armv7 install failed"; }
grep -q 'jarvis-0.1.0-armv7.tar.zst' "$tmp/install-p7.log" || fail "armv7 primary archive not selected"
[ -x "$root7/current/setup-wizard.sh" ] || fail "armv7 primary wizard not retained"
run_installer armeabi-v7a armv7l --role primary --action uninstall --primary-root "$root7" --boot-dir "$boot7" >/dev/null 2>&1 \
  || fail "primary armv7 uninstall failed"
[ ! -e "$boot7/jarvis.sh" ] || fail "primary armv7 uninstall left the boot service"

cprefix7="$tmp/cortex7"
cboot7="$tmp/cboot7"
run_installer armeabi-v7a armv7l --role cortex --cortex-prefix "$cprefix7" --boot-dir "$cboot7" >"$tmp/install-c7.log" 2>&1 \
  || { cat "$tmp/install-c7.log"; fail "cortex armv7 install failed"; }
grep -q 'jarvis-cortex-0.1.0-armv7.tar.zst' "$tmp/install-c7.log" || fail "armv7 cortex archive not selected"
[ -x "$cprefix7/setup-wizard.sh" ] || fail "armv7 cortex wizard not retained"
run_installer armeabi-v7a armv7l --role cortex --action uninstall --cortex-prefix "$cprefix7" --boot-dir "$cboot7" >/dev/null 2>&1 \
  || fail "cortex armv7 uninstall failed"
[ ! -e "$cprefix7" ] || fail "cortex armv7 uninstall left the prefix"

# ===========================================================================
# Negative tests
# ===========================================================================
# Checksum mismatch fails closed and changes nothing.
badarch="$tmp/badarch"
mkdir -p "$badarch"
cp "$archives"/jarvis-0.1.0-aarch64.tar.zst "$badarch/"
printf '0000000000000000000000000000000000000000000000000000000000000000  jarvis-0.1.0-aarch64.tar.zst\n' > "$badarch/SHA256SUMS"
badroot="$tmp/badroot"
if env PATH="$tmp/bin:$PATH" STUB_ABI=arm64-v8a STUB_MACHINE=aarch64 XCORE_ALLOW_TEST_ROOT=1 \
  sh "$here/tools/unified-install.sh" --archive-dir "$badarch" --role primary --primary-root "$badroot" --boot-dir "$tmp/badboot" >/dev/null 2>&1; then
  fail "checksum mismatch was accepted"
fi
[ ! -e "$badroot" ] || fail "checksum mismatch created a target root"

# Invalid role is rejected.
if run_installer arm64-v8a aarch64 --role invalid --primary-root "$tmp/x" --boot-dir "$tmp/xb" >/dev/null 2>&1; then
  fail "invalid role was accepted"
fi

# Missing archive fails cleanly.
if run_installer arm64-v8a aarch64 --role primary --version 9.9.9 --primary-root "$tmp/x" --boot-dir "$tmp/xb" >/dev/null 2>&1; then
  fail "missing archive was accepted"
fi

# Non-root installation is refused.
if env PATH="$tmp/bin-no-root:$PATH" STUB_ABI=arm64-v8a STUB_MACHINE=aarch64 \
  sh "$here/tools/unified-install.sh" --archive-dir "$archives" --role primary --primary-root "$tmp/x" --boot-dir "$tmp/xb" >/dev/null 2>&1; then
  fail "non-root installation was accepted"
fi

echo "unified install tests passed"
