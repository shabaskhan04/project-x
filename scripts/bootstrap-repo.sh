#!/usr/bin/env bash
# Run once, inside the unzipped kit folder: creates the git repo and (optionally) a private GitHub repo.
set -euo pipefail
cd "$(dirname "$0")/.."
git init -b main 2>/dev/null || git init
git add -A
git commit -m "Initial kit: spec, agent rules, stage briefs, scripts" || true
if command -v gh >/dev/null; then
  echo "Create a PRIVATE GitHub repo now? (y/N)"; read -r a
  if [ "$a" = "y" ]; then gh repo create jarvis-core --private --source=. --push; fi
else
  echo "Optional: install GitHub CLI 'gh', or create a private repo on github.com and 'git remote add origin ...'"
fi
echo "Next: bash scripts/start-stage.sh 0"
