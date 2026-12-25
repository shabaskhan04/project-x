#!/usr/bin/env bash
# Build the complete RC release assets and offline distribution bundle.
# Usage: bash tools/package-release.sh [git-ref-for-source-bundle]
# The git ref must be a branch or tag name (default: HEAD).
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."

TAG="v1.0.0-rc.1"
BUNDLE="project-x-${TAG}"
REF="${1:-HEAD}"
OUT="dist/release"
STAGE="$OUT/$BUNDLE"
BASE_URL="https://github.com/shabaskhan04/project-x/releases/download/${TAG}"

# Rebuild the Linux x86_64 package from this source tree.
bash tools/package-linux.sh

rm -rf "$OUT"
mkdir -p "$STAGE/android" "$STAGE/linux" "$STAGE/docs/cortex" \
         "$STAGE/deploy/cortex" "$STAGE/source"

for abi in aarch64 armv7; do
  for name in "jarvis-0.1.0-${abi}.tar.zst" \
              "jarvis-cortex-0.1.0-${abi}.tar.zst" \
              "jarvis-local-inference-0.1.0-${abi}.tar.zst"; do
    test -f "dist/$name"
    cp "dist/$name" "$STAGE/android/$name"
    cp "dist/$name" "$OUT/$name"
  done
done
cp dist/jarvis-0.1.0-linux-x86_64.tar.zst "$STAGE/linux/"
cp dist/jarvis-0.1.0-linux-x86_64.tar.zst "$OUT/"
(cd "$STAGE/linux" && sha256sum jarvis-0.1.0-linux-x86_64.tar.zst > SHA256SUMS)

cp tools/unified-install.sh "$STAGE/unified-install.sh"
cp tools/setup-wizard.sh "$STAGE/setup-wizard.sh"
cp README.md "$STAGE/README.md"
cp docs/INSTALLATION.md "$STAGE/INSTALLATION.md"
cp docs/TESTING_GUIDE.md "$STAGE/TESTING_GUIDE.md"
chmod 755 "$STAGE/unified-install.sh" "$STAGE/setup-wizard.sh"
cp docs/cortex/*.md "$STAGE/docs/cortex/"
cp deploy/cortex/*.env.example "$STAGE/deploy/cortex/"

git bundle create "$STAGE/source/${BUNDLE}-source.bundle" "$REF"

# Flat release assets uploaded to GitHub.
cp tools/unified-install.sh "$OUT/unified-install.sh"
cp tools/setup-wizard.sh "$OUT/setup-wizard.sh"
cp docs/INSTALLATION.md "$OUT/INSTALLATION.md"
cp docs/TESTING_GUIDE.md "$OUT/TESTING_GUIDE.md"
cp docs/RELEASE_NOTES_v1.0.0-rc.1.md "$OUT/RELEASE_NOTES.md"

# Checksums cover the individual downloadable assets (not the bundle itself,
# which would recurse, and not the checksum file).
( cd "$OUT"
  find . -maxdepth 1 -type f ! -name SHA256SUMS ! -name '*.tar.gz' -printf '%f\n' \
    | sort | while IFS= read -r f; do sha256sum "$f"; done > SHA256SUMS
)
# Bundle checksums use the bundle's own relative layout.
( cd "$STAGE"
  find . -type f ! -name SHA256SUMS -printf '%P\n' | sort \
    | while IFS= read -r f; do sha256sum "$f"; done > SHA256SUMS
)

tar --sort=name --mtime=@0 --owner=0 --group=0 --mode=u+rwX,go+rX,go-w \
  -czf "$OUT/${BUNDLE}.tar.gz" -C "$OUT" "$BUNDLE"
sha256sum "$OUT/${BUNDLE}.tar.gz" > "$OUT/${BUNDLE}.tar.gz.sha256"

echo "Release assets:"
( cd "$OUT" && ls -1 )
echo
cat "$OUT/SHA256SUMS"
cat "$OUT/${BUNDLE}.tar.gz.sha256"
echo "Upload base URL: $BASE_URL"
