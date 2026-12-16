#!/usr/bin/env bash
# Host test for scripts/setup-all.sh using stubbed system tools.
set -euo pipefail

ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
SCRIPT="$ROOT/scripts/setup-all.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

bash -n "$SCRIPT"
if command -v shellcheck >/dev/null 2>&1; then
  shellcheck "$SCRIPT"
fi
bash "$SCRIPT" --help | grep -q "one-command setup"

repo="$work/repo"
bin="$work/bin"
home="$work/home"
ndk="$work/ndk"
mkdir -p "$repo/scripts" "$bin" "$home" "$ndk"
cp "$SCRIPT" "$repo/scripts/setup-all.sh"
printf '[workspace]\n' >"$repo/Cargo.toml"

cat >"$repo/scripts/setup-linux.sh" <<'SH'
#!/usr/bin/env bash
printf 'called\n' >>"${TEST_LOG:?}/tool-setup"
SH
cat >"$repo/scripts/setup-ndk.sh" <<'SH'
#!/usr/bin/env bash
printf 'called %s\n' "$*" >>"${TEST_LOG:?}/ndk-setup"
SH
cat >"$repo/xcore.sh" <<'SH'
#!/usr/bin/env bash
printf '%s\n' "$*" >>"${TEST_LOG:?}/xcore"
SH
chmod +x "$repo/scripts/"*.sh "$repo/xcore.sh"

# Stubs keep the test independent of the host toolchain.
for name in cc cmake pkg-config git curl unzip zstd jq sqlite3 shellcheck rustc node npm \
  cargo-ndk cargo-deny cargo-audit; do
  printf '#!/usr/bin/env bash\nexit 0\n' >"$bin/$name"
  chmod +x "$bin/$name"
done
cat >"$bin/python3" <<'SH'
#!/usr/bin/env bash
exit 0
SH
chmod +x "$bin/python3"
cat >"$bin/rustup" <<'SH'
#!/usr/bin/env bash
if [ "$1" = target ] && [ "$2" = list ] && [ "$3" = --installed ]; then
  printf 'aarch64-linux-android\narmv7-linux-androideabi\n'
fi
exit 0
SH
chmod +x "$bin/rustup"
cat >"$bin/cargo" <<'SH'
#!/usr/bin/env bash
if [ "${1:-}" = build ]; then
  mkdir -p target/debug
  printf '#!/usr/bin/env bash\nexit 0\n' >target/debug/jarvis
  chmod +x target/debug/jarvis
fi
exit 0
SH
chmod +x "$bin/cargo"

run_setup() {
  local path="$bin:/usr/bin:/bin"
  env -i PATH="$path" HOME="$home" TEST_LOG="$work" \
    ANDROID_NDK_HOME="$ndk" XCORE_HOME="$work/data" \
    bash "$repo/scripts/setup-all.sh" "$@"
}

# Happy path: tools and NDK present, build runs, xcore setup is called, checks skipped.
run_setup --yes --no-checks >/dev/null
grep -q 'setup' "$work/xcore"
test ! -e "$work/tool-setup"
test ! -e "$work/ndk-setup"
test -x "$repo/target/debug/jarvis"

# Missing cargo tool calls the tool setup script.
rm -f "$work/xcore" "$bin/cargo-ndk"
run_setup --yes --no-checks >/dev/null
grep -q 'called' "$work/tool-setup"

# Missing NDK calls the NDK setup script; failure to download still lets laptop X start.
rm -f "$work/xcore"
ANDROID_NDK_HOME="" env -i PATH="$bin:/usr/bin:/bin" HOME="$home" TEST_LOG="$work" \
  XCORE_HOME="$work/data" bash "$repo/scripts/setup-all.sh" --yes --no-checks >/dev/null
grep -q 'called r26d' "$work/ndk-setup"
grep -q 'setup' "$work/xcore"

echo "setup-all tests passed"
