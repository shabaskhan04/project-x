#!/bin/sh
# Actual installation tests for tools/unified-install.sh in isolated temporary
# roots. Uses fixture packages (the real installer, wizard, boot and uninstall
# scripts plus stub gateway/cortex binaries) for both roles and both ABIs.
#
# Covers for both ARM64 and ARMv7, for both Primary and Cortex: install,
# configuration through the retained setup wizard, upgrade, rollback, restart
# through the generated boot scripts, Cortex child environment propagation,
# data preservation, uninstall, checksum mismatch fail-closed, invalid role,
# missing archive and ABI selection. No dry-run is used for lifecycle tests.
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
    # Record the actual inherited environment before logging the start.
    env | sort > "extension.env.\$\$"
    echo "\$\$" > extension.pid
    printf '%s %s\n' "\$FIXTURE_VERSION" "\$\$" >> extension.log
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
make_primary_pkg "$tmp/pkg-p2v7" 0.2.0 armeabi-v7a armv7
make_cortex_pkg "$tmp/pkg-c1" 0.1.0 arm64-v8a aarch64
make_cortex_pkg "$tmp/pkg-c2" 0.2.0 arm64-v8a aarch64
make_cortex_pkg "$tmp/pkg-c1v7" 0.1.0 armeabi-v7a armv7
make_cortex_pkg "$tmp/pkg-c2v7" 0.2.0 armeabi-v7a armv7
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
  while [ "$i" -lt 120 ]; do
    if eval "$1"; then return 0; fi
    /bin/sleep 0.1
    i=$((i + 1))
  done
  fail "timed out waiting for $what"
}

# Assert that the launched Cortex stub received the configured values.
assert_cortex_child_env() {
  cenv_file=$1
  cenv_root=$2
  cenv_tag=$3
  for expected in \
    "CORTEX_INFERENCE_PEER=100.64.0.5:9844" \
    "CORTEX_INFERENCE_DIR=$cenv_root/identity" \
    "CORTEX_IDENTITY_DIR=$cenv_root/identity" \
    "CORTEX_AGENT_MODE=deterministic" \
    "CORTEX_GRAPH_DEPTH=4" \
    "CORTEX_RESERVE_MB=420" \
    "CORTEX_HEAVY_CONCURRENCY=2" \
    "CORTEX_TICK_SECONDS=30" \
    "CORTEX_ADDR=0.0.0.0:9844" \
    "CORTEX_DB=$cenv_root/state/cortex.db" \
    "CORTEX_MODE=cortex"; do
    grep -qx "$expected" "$cenv_file" || fail "cortex child env missing '$expected' on $cenv_tag"
  done
}

# ===========================================================================
# Primary (X Core) lifecycle, run for ARM64 and ARMv7
# ===========================================================================
primary_lifecycle() {
  p_abi=$1; p_machine=$2; p_arch=$3; p_root=$4; p_boot=$5; p_tag=$6

  run_installer "$p_abi" "$p_machine" --role primary --primary-root "$p_root" --boot-dir "$p_boot" >"$tmp/install-p-$p_tag.log" 2>&1 \
    || { cat "$tmp/install-p-$p_tag.log"; fail "primary $p_tag install failed"; }
  grep -q "jarvis-0.1.0-$p_arch.tar.zst" "$tmp/install-p-$p_tag.log" || fail "primary $p_tag archive not selected"
  [ -L "$p_root/current" ] || fail "primary $p_tag current symlink missing"
  [ -x "$p_root/current/setup-wizard.sh" ] || fail "primary $p_tag setup wizard not retained and executable"
  [ -x "$p_root/current/install.sh" ] || fail "primary $p_tag install.sh missing in release"
  [ -f "$p_boot/jarvis.sh" ] || fail "primary $p_tag boot service missing"
  [ "$(stat -c %a "$p_boot/jarvis.sh")" = "700" ] || fail "primary $p_tag boot service mode is not 700"
  grep -q "sh $p_root/current/setup-wizard.sh" "$tmp/install-p-$p_tag.log" || fail "primary $p_tag installer did not print permanent wizard path"
  ! grep -q "xcore-install" "$tmp/install-p-$p_tag.log" || fail "primary $p_tag installer prints temporary wizard path"
  grep -q '0.1.0' "$p_root/current/jarvis" || fail "primary $p_tag v1 not installed"
  sh -n "$p_root/current/setup-wizard.sh" || fail "primary $p_tag installed wizard is not valid sh"

  # Configuration through the installed wizard (pty input, no source checkout).
  printf '\n\n\n\n\n1\nfixture-key\n1\n\n\n\n\n\n' | script -qec "env PATH=\"$tmp/bin:$PATH\" STUB_ABI=$p_abi STUB_MACHINE=$p_machine XCORE_ROLE=1 XCORE_ALLOW_TEST_ROOT=1 sh '$p_root/current/setup-wizard.sh'" /dev/null >"$tmp/wizard-p-$p_tag.log" 2>&1 \
    || { cat "$tmp/wizard-p-$p_tag.log"; fail "primary $p_tag wizard configuration failed"; }
  [ -f "$p_root/wizard.env" ] || fail "primary $p_tag wizard profile not written"
  [ "$(stat -c %a "$p_root/wizard.env")" = "600" ] || fail "primary $p_tag wizard profile mode is not 600"
  grep -q "XCORE_OWNER_NAME=" "$p_root/wizard.env" || fail "primary $p_tag owner profile missing"
  grep -qx 'providers' "$p_root/providers.args" || fail "primary $p_tag provider was not configured through the installed gateway"
  grep -qx 'add' "$p_root/providers.args" || fail "primary $p_tag providers add was not called"
  grep -qx 'groq' "$p_root/providers.args" || fail "primary $p_tag provider kind not passed"
  grep -qx 'fixture-model' "$p_root/providers.args" || fail "primary $p_tag discovered model not passed"
  grep -qx 'fixture-key' "$p_root/providers.stdin" || fail "primary $p_tag provider key not passed on stdin"
  grep -qx 'routing' "$p_root/routing.args" || fail "primary $p_tag routing was not configured"
  grep -qx 'automatic' "$p_root/routing.args" || fail "primary $p_tag routing mode not configured"
  wait_for "primary $p_tag temporary setup gateway stop" "[ ! -f '$p_root/jarvis.sock' ]"
  ! grep -qi "xcore.sh is not present" "$tmp/wizard-p-$p_tag.log" || fail "primary $p_tag packaged wizard still requires xcore.sh"

  # Upgrade keeps data and previous release, and retains the wizard.
  printf 'keep-me\n' > "$p_root/jarvis.db"
  run_installer "$p_abi" "$p_machine" --role primary --action upgrade --version 0.2.0 --primary-root "$p_root" --boot-dir "$p_boot" >"$tmp/upgrade-p-$p_tag.log" 2>&1 \
    || { cat "$tmp/upgrade-p-$p_tag.log"; fail "primary $p_tag upgrade failed"; }
  grep -q '0.2.0' "$p_root/current/jarvis" || fail "primary $p_tag v2 not current after upgrade"
  [ "$(ls -d "$p_root"/release-* | wc -l)" = "2" ] || fail "primary $p_tag previous release not kept"
  [ "$(cat "$p_root/jarvis.db")" = "keep-me" ] || fail "primary $p_tag data lost on upgrade"
  [ -x "$p_root/current/setup-wizard.sh" ] || fail "primary $p_tag wizard lost on upgrade"
  grep -q "sh $p_root/current/setup-wizard.sh" "$tmp/upgrade-p-$p_tag.log" || fail "primary $p_tag upgrade did not print permanent wizard path"

  # Restart through the generated boot service.
  PATH="$tmp/bin:$PATH" STUB_ABI="$p_abi" STUB_MACHINE="$p_machine" setsid sh "$p_boot/jarvis.sh" >/dev/null 2>&1 &
  bootpid=$!
  wait_for "primary $p_tag boot service" "[ -f '$p_root/served-version' ] && [ \"\$(cat '$p_root/served-version')\" = '0.2.0' ]"
  kill -TERM "-$bootpid" 2>/dev/null || true
  /bin/sleep 1.2
  rm -f "$p_root/jarvis.sock"
  [ "$(wc -l < "$p_root/served-starts")" -ge 1 ] || fail "primary $p_tag boot service did not start the gateway"

  # Rollback switches to the previous release; restart again runs the old version.
  run_installer "$p_abi" "$p_machine" --role primary --action rollback --primary-root "$p_root" --boot-dir "$p_boot" >"$tmp/rollback-p-$p_tag.log" 2>&1 \
    || { cat "$tmp/rollback-p-$p_tag.log"; fail "primary $p_tag rollback failed"; }
  grep -q '0.1.0' "$p_root/current/jarvis" || fail "primary $p_tag rollback did not restore v1"
  [ "$(cat "$p_root/jarvis.db")" = "keep-me" ] || fail "primary $p_tag data lost on rollback"
  [ -x "$p_root/current/setup-wizard.sh" ] || fail "primary $p_tag wizard lost on rollback"
  starts_before=$(wc -l < "$p_root/served-starts")
  PATH="$tmp/bin:$PATH" STUB_ABI="$p_abi" STUB_MACHINE="$p_machine" setsid sh "$p_boot/jarvis.sh" >/dev/null 2>&1 &
  bootpid=$!
  wait_for "primary $p_tag boot service after rollback" "[ -f '$p_root/served-version' ] && [ \"\$(cat '$p_root/served-version')\" = '0.1.0' ]"
  kill -TERM "-$bootpid" 2>/dev/null || true
  /bin/sleep 1.2
  rm -f "$p_root/jarvis.sock"
  [ "$(wc -l < "$p_root/served-starts")" -gt "$starts_before" ] || fail "primary $p_tag restart after rollback did not start the gateway"

  # Uninstall removes the service and release links, keeps personal data.
  run_installer "$p_abi" "$p_machine" --role primary --action uninstall --primary-root "$p_root" --boot-dir "$p_boot" >"$tmp/uninstall-p-$p_tag.log" 2>&1 \
    || { cat "$tmp/uninstall-p-$p_tag.log"; fail "primary $p_tag uninstall failed"; }
  [ ! -e "$p_boot/jarvis.sh" ] || fail "primary $p_tag uninstall left the boot service"
  [ ! -e "$p_root/current" ] || fail "primary $p_tag uninstall left the current link"
  [ "$(ls -d "$p_root"/release-* 2>/dev/null | wc -l)" = "0" ] || fail "primary $p_tag uninstall left release directories"
  [ "$(cat "$p_root/jarvis.db")" = "keep-me" ] || fail "primary $p_tag uninstall deleted personal data"
}

# ===========================================================================
# Cortex (X Cortex) lifecycle, run for ARM64 and ARMv7
# ===========================================================================
cortex_lifecycle() {
  c_abi=$1; c_machine=$2; c_arch=$3; c_root=$4; c_boot=$5; c_tag=$6

  run_installer "$c_abi" "$c_machine" --role cortex --cortex-prefix "$c_root" --boot-dir "$c_boot" >"$tmp/install-c-$c_tag.log" 2>&1 \
    || { cat "$tmp/install-c-$c_tag.log"; fail "cortex $c_tag install failed"; }
  grep -q "jarvis-cortex-0.1.0-$c_arch.tar.zst" "$tmp/install-c-$c_tag.log" || fail "cortex $c_tag archive not selected"
  [ -x "$c_root/cortexd" ] || fail "cortex $c_tag cortexd not installed"
  grep -q '0.1.0' "$c_root/cortexd" || fail "cortex $c_tag v1 not installed"
  [ -f "$c_root/cortex.env" ] || fail "cortex $c_tag cortex.env missing"
  [ "$(stat -c %a "$c_root/cortex.env")" = "600" ] || fail "cortex $c_tag cortex.env mode is not 600"
  [ "$(stat -c %a "$c_root")" = "700" ] || fail "cortex $c_tag prefix mode is not 700"
  [ "$(stat -c %a "$c_root/state")" = "700" ] || fail "cortex $c_tag state mode is not 700"
  [ -x "$c_root/setup-wizard.sh" ] || fail "cortex $c_tag setup wizard not retained and executable"
  [ -x "$c_root/start-cortex.sh" ] || fail "cortex $c_tag start script not retained"
  [ -x "$c_root/scripts/cortex-android-install.sh" ] || fail "cortex $c_tag install script not retained"
  [ -f "$c_boot/jarvis-cortex.sh" ] || fail "cortex $c_tag boot service missing"
  [ "$(stat -c %a "$c_boot/jarvis-cortex.sh")" = "700" ] || fail "cortex $c_tag boot service mode is not 700"
  grep -q "sh $c_root/setup-wizard.sh" "$tmp/install-c-$c_tag.log" || fail "cortex $c_tag install did not print permanent wizard path"
  ! grep -q "xcore-install" "$tmp/install-c-$c_tag.log" || fail "cortex $c_tag install prints temporary wizard path"
  sh -n "$c_root/setup-wizard.sh" || fail "cortex $c_tag installed wizard is not valid sh"

  # Configure Cortex through the retained wizard. No cloud credentials requested.
  # Use non-default values so every propagated setting is checked.
  printf 'X Cortex\n100.64.0.5:9844\n0.0.0.0:9844\n%s\n%s/identity\n420\n2\n4\ndeterministic\n30\n\n' "$c_root" "$c_root" \
    | script -qec "env PATH=\"$tmp/bin:$PATH\" STUB_ABI=$c_abi STUB_MACHINE=$c_machine XCORE_ROLE=2 sh '$c_root/setup-wizard.sh'" /dev/null >"$tmp/wizard-c-$c_tag.log" 2>&1 \
    || { cat "$tmp/wizard-c-$c_tag.log"; fail "cortex $c_tag wizard configuration failed"; }
  grep -qx "CORTEX_INFERENCE_PEER='100.64.0.5:9844'" "$c_root/cortex.env" || fail "cortex $c_tag wizard did not write primary address"
  grep -qx "CORTEX_INFERENCE_DIR='$c_root/identity'" "$c_root/cortex.env" || fail "cortex $c_tag wizard did not write inference directory"
  grep -qx "CORTEX_IDENTITY_DIR='$c_root/identity'" "$c_root/cortex.env" || fail "cortex $c_tag wizard did not write identity directory"
  grep -qx "CORTEX_DB='$c_root/state/cortex.db'" "$c_root/cortex.env" || fail "cortex $c_tag wizard did not use installed prefix"
  grep -qx "CORTEX_AGENT_MODE='deterministic'" "$c_root/cortex.env" || fail "cortex $c_tag agent mode missing"
  grep -qx "CORTEX_GRAPH_DEPTH='4'" "$c_root/cortex.env" || fail "cortex $c_tag graph depth missing"
  grep -qx "CORTEX_RESERVE_MB='420'" "$c_root/cortex.env" || fail "cortex $c_tag reserve missing"
  grep -qx "CORTEX_HEAVY_CONCURRENCY='2'" "$c_root/cortex.env" || fail "cortex $c_tag concurrency missing"
  grep -qx "CORTEX_TICK_SECONDS='30'" "$c_root/cortex.env" || fail "cortex $c_tag tick missing"
  [ "$(stat -c %a "$c_root/cortex.env")" = "600" ] || fail "cortex $c_tag wizard env mode is not 600"
  [ -f "$c_root/identity/node.der" ] && [ -f "$c_root/identity/key.der" ] || fail "cortex $c_tag identity not generated"
  [ "$(stat -c %a "$c_root/identity/key.der")" = "600" ] || fail "cortex $c_tag identity key mode is not 600"
  [ -x "$c_root/setup-wizard.sh" ] || fail "cortex $c_tag wizard lost during configuration"
  node_hash=$(sha256sum "$c_root/identity/node.der" | awk '{print $1}')
  key_hash=$(sha256sum "$c_root/identity/key.der" | awk '{print $1}')

  # Upgrade keeps identity/state, backs up the previous binary and keeps wizard.
  printf 'derived-state\n' > "$c_root/state/cortex.db"
  run_installer "$c_abi" "$c_machine" --role cortex --action upgrade --version 0.2.0 --cortex-prefix "$c_root" --boot-dir "$c_boot" >"$tmp/upgrade-c-$c_tag.log" 2>&1 \
    || { cat "$tmp/upgrade-c-$c_tag.log"; fail "cortex $c_tag upgrade failed"; }
  [ "$("$c_root/cortexd" version)" = "0.2.0" ] || fail "cortex $c_tag v2 not installed"
  [ -f "$c_root/cortexd.prev" ] && [ "$("$c_root/cortexd.prev" version)" = "0.1.0" ] || fail "cortex $c_tag previous binary not kept"
  [ "$(cat "$c_root/state/cortex.db")" = "derived-state" ] || fail "cortex $c_tag state lost on upgrade"
  [ "$(sha256sum "$c_root/identity/node.der" | awk '{print $1}')" = "$node_hash" ] || fail "cortex $c_tag identity node changed on upgrade"
  [ "$(sha256sum "$c_root/identity/key.der" | awk '{print $1}')" = "$key_hash" ] || fail "cortex $c_tag identity key changed on upgrade"
  grep -qx "CORTEX_INFERENCE_PEER='100.64.0.5:9844'" "$c_root/cortex.env" || fail "cortex $c_tag env lost on upgrade"
  [ -x "$c_root/setup-wizard.sh" ] || fail "cortex $c_tag wizard lost on upgrade"

  # Restart through the generated boot service and check inherited environment.
  PATH="$tmp/bin:$PATH" STUB_ABI="$c_abi" STUB_MACHINE="$c_machine" sh "$c_boot/jarvis-cortex.sh" >/dev/null 2>&1 || fail "cortex $c_tag boot service script failed"
  wait_for "cortex $c_tag first start" "[ -s '$c_root/extension.log' ]"
  grep -q '^0.2.0 ' "$c_root/extension.log" || fail "cortex $c_tag boot service did not start v2"
  cpid=$(cat "$c_root/extension.pid")
  assert_cortex_child_env "$c_root/extension.env.$cpid" "$c_root" "$c_tag first start"
  kill -TERM "$cpid" 2>/dev/null || true
  /bin/sleep 1.2

  PATH="$tmp/bin:$PATH" STUB_ABI="$c_abi" STUB_MACHINE="$c_machine" sh "$c_boot/jarvis-cortex.sh" >/dev/null 2>&1 || fail "cortex $c_tag boot service script failed on restart"
  wait_for "cortex $c_tag restart" "[ \"\$(wc -l < '$c_root/extension.log')\" -ge 2 ]"
  cpid=$(cat "$c_root/extension.pid")
  assert_cortex_child_env "$c_root/extension.env.$cpid" "$c_root" "$c_tag restart"
  kill -TERM "$cpid" 2>/dev/null || true
  /bin/sleep 1.2

  # Tampered configuration must be rejected before cortexd starts.
  cp "$c_root/cortex.env" "$c_root/cortex.env.good"
  starts_before=$(wc -l < "$c_root/extension.log")
  {
    printf '# tampered\n'
    printf "CORTEX_INFERENCE_PEER='100.64.0.5:9844'; touch %s/pwned\n" "$c_root"
  } > "$c_root/cortex.env"
  PATH="$tmp/bin:$PATH" STUB_ABI="$c_abi" STUB_MACHINE="$c_machine" sh "$c_boot/jarvis-cortex.sh" >"$c_root/tamper.log" 2>&1 || true
  wait_for "cortex $c_tag env validation" "grep -q 'cortex.env:' '$c_root/tamper.log'"
  [ "$(wc -l < "$c_root/extension.log")" = "$starts_before" ] || fail "cortex $c_tag started with invalid environment"
  [ ! -e "$c_root/pwned" ] || fail "cortex $c_tag executed injected command from cortex.env"
  mv -f "$c_root/cortex.env.good" "$c_root/cortex.env"

  # Rollback restores cortexd.prev and keeps data and identity.
  run_installer "$c_abi" "$c_machine" --role cortex --action rollback --cortex-prefix "$c_root" --boot-dir "$c_boot" >"$tmp/rollback-c-$c_tag.log" 2>&1 \
    || { cat "$tmp/rollback-c-$c_tag.log"; fail "cortex $c_tag rollback failed"; }
  [ "$("$c_root/cortexd" version)" = "0.1.0" ] || fail "cortex $c_tag rollback did not restore v1"
  [ "$(cat "$c_root/state/cortex.db")" = "derived-state" ] || fail "cortex $c_tag state lost on rollback"
  [ "$(sha256sum "$c_root/identity/node.der" | awk '{print $1}')" = "$node_hash" ] || fail "cortex $c_tag identity node changed on rollback"
  [ -x "$c_root/setup-wizard.sh" ] || fail "cortex $c_tag wizard lost on rollback"

  # Uninstall removes the prefix and boot service.
  run_installer "$c_abi" "$c_machine" --role cortex --action uninstall --cortex-prefix "$c_root" --boot-dir "$c_boot" >"$tmp/uninstall-c-$c_tag.log" 2>&1 \
    || { cat "$tmp/uninstall-c-$c_tag.log"; fail "cortex $c_tag uninstall failed"; }
  [ ! -e "$c_root" ] || fail "cortex $c_tag uninstall left the prefix"
  [ ! -e "$c_boot/jarvis-cortex.sh" ] || fail "cortex $c_tag uninstall left the boot service"
}

primary_lifecycle arm64-v8a aarch64 aarch64 "$tmp/root" "$tmp/boot" arm64
primary_lifecycle armeabi-v7a armv7l armv7 "$tmp/root7" "$tmp/boot7" armv7
cortex_lifecycle arm64-v8a aarch64 aarch64 "$tmp/cortex" "$tmp/cboot" arm64
cortex_lifecycle armeabi-v7a armv7l armv7 "$tmp/cortex7" "$tmp/cboot7" armv7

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
mkdir -p "$tmp/bin-no-root"
for t in id uname; do
  if [ "$t" = id ]; then
    printf '#!/bin/sh\necho 1000\n' > "$tmp/bin-no-root/id"
  else
    cp "$tmp/bin/uname" "$tmp/bin-no-root/uname"
  fi
done
chmod +x "$tmp/bin-no-root/"*
if env PATH="$tmp/bin-no-root:$PATH" STUB_ABI=arm64-v8a STUB_MACHINE=aarch64 \
  sh "$here/tools/unified-install.sh" --archive-dir "$archives" --role primary --primary-root "$tmp/x" --boot-dir "$tmp/xb" >/dev/null 2>&1; then
  fail "non-root installation was accepted"
fi

echo "unified install tests passed"
