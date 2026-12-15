#!/bin/bash
set -euo pipefail
cargo build --release -p jarvis-storage --bin jarvis
mkdir -p target
work=$(mktemp -d target/ingest.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
python3 - "$work" <<'PY'
from pathlib import Path
import sys
with (Path(sys.argv[1])/'sample.txt').open('w') as f:
    for i in range(50000):
        print(f'Garden observation item{i} in Pune\n',file=f)
PY
time target/release/jarvis ingest "$work/data.jbundle" --fake "$work/sample.txt" > "$work/report"
tail -1 "$work/report"
time (cd "$work" && ../../target/release/jarvis import data.jbundle) | tee "$work/local"
grep -qx "Imported 50000 chunks" "$work/local"
head -20000 "$work/sample.txt" > "$work/small.txt"
target/release/jarvis ingest "$work/small.jbundle" --fake "$work/small.txt" > "$work/report"
time ci/limits.sh sh -ec 'cd /tmp && /work/target/release/jarvis import "$1"' sh "/work/$work/small.jbundle" | tee "$work/result"
grep -qx 'Imported 10000 chunks' "$work/result"
