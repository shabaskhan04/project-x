#!/usr/bin/env bash
# Build a reproducible Linux x86_64 release candidate. This does not publish.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
mkdir -p dist
cargo build --release --locked -p jarvis-gateway --bin jarvis
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root="$work/jarvis-linux-x86_64"
mkdir -p "$root/scripts" "$root/docs" "$root/tools/worker"
install -m 755 target/release/jarvis "$root/jarvis"
install -m 755 xcore.sh "$root/xcore.sh"
install -m 755 scripts/install-linux.sh "$root/scripts/install-linux.sh"
install -m 755 tools/worker/worker.py "$root/tools/worker/worker.py"
install -m 755 tools/worker/daemon.py "$root/tools/worker/daemon.py"
install -m 644 tools/worker/README.md "$root/tools/worker/README.md"
install -m 644 LICENSE "$root/LICENSE"
install -m 644 Cargo.lock "$root/Cargo.lock"
install -m 644 README.md "$root/README.md"
for doc in OPERATIONS.md SECURITY.md LINUX_OWNER_TESTING.md A10_DEPLOYMENT.md LINUX_TO_A10_MIGRATION.md INSTALLATION.md TESTING_GUIDE.md QUICK_START.md; do
  [ -f "docs/$doc" ] && install -m 644 "docs/$doc" "$root/docs/$doc"
done
mkdir -p "$root/docs/cortex"
for doc in docs/cortex/*.md; do
  [ -f "$doc" ] && install -m 644 "$doc" "$root/$doc"
done
version=$(python3 - <<'PY'
import tomllib
from pathlib import Path
pkgs = tomllib.loads(Path("Cargo.lock").read_text())["package"]
print(next(p["version"] for p in pkgs if p["name"] == "jarvis-gateway"))
PY
)
commit=$(git rev-parse --short HEAD 2>/dev/null || echo unknown)
printf '%s\ncommit=%s\n' "$version" "$commit" > "$root/VERSION"
python3 - <<'PY' > "$root/sbom.json"
import json, tomllib
from pathlib import Path
pkgs = tomllib.loads(Path("Cargo.lock").read_text())["package"]
print(json.dumps({"cargo": pkgs, "native": {"llama.cpp": "b5046", "whisper.cpp": "v1.7.5", "espeak-ng": "1.52.0"}}, sort_keys=True))
PY
cat > "$root/README-RELEASE.md" <<'EOF'
# Project-X Linux release candidate

No-root install from this extracted directory:

    bash scripts/install-linux.sh

The installer verifies SHA256SUMS, keeps data in `~/.local/share/project-x`
(or `$XCORE_HOME`), builds nothing, and starts the gateway offline unless you
choose to enter a provider key during setup.

Commands after install: `xcore` (chat), `xcore start`, `xcore stop`,
`xcore restart`, `xcore status`, `xcore diagnose`, `xcore configure`,
`xcore backup [file]`, `xcore restore FILE`, `xcore update`, `xcore uninstall`
(add `--purge` to remove personal data).

Backup: `xcore backup` writes a private JSON archive mode 600. For encrypted
offline/cloud backup use the Supabase backup flow in docs/OPERATIONS.md.
Rollback: extract the previous release package and run its install script;
personal data is kept. `xcore restore FILE` restores a local archive.
EOF
( cd "$root" && find . -type f ! -name SHA256SUMS ! -name manifest.json -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS )
python3 - "$root" <<'PY'
import hashlib, json, sys
from pathlib import Path
root = Path(sys.argv[1])
files = {}
for p in sorted(root.rglob("*")):
    if p.is_file() and p.name != "manifest.json":
        files[str(p.relative_to(root))] = hashlib.sha256(p.read_bytes()).hexdigest()
(root / "manifest.json").write_text(json.dumps(files, indent=2, sort_keys=True) + "\n")
PY
archive="dist/jarvis-${version}-linux-x86_64.tar.zst"
tar --sort=name --mtime=@0 --owner=0 --group=0 --mode=u+rwX,go+rX,go-w \
  -I "zstd -T1" -cf "$archive" -C "$work" jarvis-linux-x86_64
sha256sum "$archive" | tee "$archive.sha256"
