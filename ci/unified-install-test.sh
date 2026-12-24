#!/bin/sh
# Host test for tools/unified-install.sh against the built archives in dist/.
# Uses stubs for getprop and uname to select each ABI. Runs with --dry-run only,
# so no root and no device are needed.
set -eu
cd "$(dirname "$0")/.."
here=$(pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin"
cp tools/unified-install.sh "$tmp/unified-install.sh"
for arch in aarch64 armv7; do
  for f in "jarvis-0.1.0-$arch.tar.zst" "jarvis-cortex-0.1.0-$arch.tar.zst" "jarvis-local-inference-0.1.0-$arch.tar.zst"; do
    test -f "dist/$f" || { echo "missing dist/$f"; exit 1; }
    ln -sf "$here/dist/$f" "$tmp/$f"
  done
done
(cd dist && sha256sum jarvis-0.1.0-*.tar.zst jarvis-cortex-0.1.0-*.tar.zst jarvis-local-inference-0.1.0-*.tar.zst) > "$tmp/SHA256SUMS"

printf '#!/bin/sh\necho arm64-v8a\n' > "$tmp/bin/getprop"
printf '#!/bin/sh\necho aarch64\n' > "$tmp/bin/uname"
chmod +x "$tmp/bin/getprop" "$tmp/bin/uname"
out=$(PATH="$tmp/bin:$PATH" sh "$tmp/unified-install.sh" --role primary --archive-dir "$tmp" --dry-run)
echo "$out" | grep -q "Detected ABI: arm64-v8a"
echo "$out" | grep -q "Checksum verified for jarvis-0.1.0-aarch64.tar.zst"
echo "$out" | grep -q "role=primary ABI=arm64-v8a archive=.*jarvis-0.1.0-aarch64.tar.zst"

out=$(PATH="$tmp/bin:$PATH" sh "$tmp/unified-install.sh" --role cortex --with-local --archive-dir "$tmp" --dry-run)
echo "$out" | grep -q "Checksum verified for jarvis-cortex-0.1.0-aarch64.tar.zst"
echo "$out" | grep -q "Checksum verified for jarvis-local-inference-0.1.0-aarch64.tar.zst"
echo "$out" | grep -q "role=cortex ABI=arm64-v8a archive=.*jarvis-cortex-0.1.0-aarch64.tar.zst"

printf '#!/bin/sh\necho armeabi-v7a\n' > "$tmp/bin/getprop"
printf '#!/bin/sh\necho armv7l\n' > "$tmp/bin/uname"
out=$(PATH="$tmp/bin:$PATH" sh "$tmp/unified-install.sh" --role primary --archive-dir "$tmp" --dry-run)
echo "$out" | grep -q "Detected ABI: armeabi-v7a"
echo "$out" | grep -q "Checksum verified for jarvis-0.1.0-armv7.tar.zst"

out=$(PATH="$tmp/bin:$PATH" sh "$tmp/unified-install.sh" --role cortex --archive-dir "$tmp" --dry-run)
echo "$out" | grep -q "Checksum verified for jarvis-cortex-0.1.0-armv7.tar.zst"

# A bad checksum must fail closed.
printf '#!/bin/sh\necho bad\n' > "$tmp/bin/getprop"
printf '#!/bin/sh\necho armv7l\n' > "$tmp/bin/uname"
printf 'x  jarvis-0.1.0-armv7.tar.zst\n' > "$tmp/SHA256SUMS"
if PATH="$tmp/bin:$PATH" sh "$tmp/unified-install.sh" --role primary --archive-dir "$tmp" --dry-run >/dev/null 2>&1; then
  echo "checksum mismatch was accepted"; exit 1
fi

echo "unified install tests passed"
