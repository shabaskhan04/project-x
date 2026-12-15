#!/usr/bin/env bash
# Usage: bash scripts/finish-stage.sh 3
# Runs the checks; if green, commits, tags, and merges the stage branch into main.
set -euo pipefail
cd "$(dirname "$0")/.."
N=$(printf "%02d" "$((10#${1:?usage: finish-stage.sh <n>}))")
bash scripts/check.sh || { echo "Checks failed. Fix them first (see prompts/03-fix-failing-checks.md)."; exit 1; }
echo "Have you read the diff and docs/PROGRESS.md? (y/N)"; read -r ans
[ "$ans" = "y" ] || { echo "Review first."; exit 1; }
git add -A
git commit -m "Stage $N complete" || echo "(nothing new to commit)"
git tag -f "stage-$N-done"
MAIN=$(git show-ref --verify --quiet refs/heads/main && echo main || echo master)
git checkout "$MAIN"
git merge --no-ff "stage-$N" -m "Merge stage $N"
echo "Stage $N merged into $MAIN and tagged stage-$N-done."
