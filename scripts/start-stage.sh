#!/usr/bin/env bash
# Usage: bash scripts/start-stage.sh 3
# Creates a branch, builds the session prompt for stage N, saves it, and launches Codex if installed.
set -euo pipefail
cd "$(dirname "$0")/.."
N_RAW="${1:?usage: start-stage.sh <stage number 0-16>}"
N=$(printf "%02d" "$((10#$N_RAW))")
NEXT=$(printf "%02d" "$((10#$N_RAW + 1))")
[ -f "docs/stages/stage-$N.md" ] || { echo "No brief docs/stages/stage-$N.md"; exit 1; }

git rev-parse --git-dir >/dev/null 2>&1 || { echo "Not a git repo. Run: git init && git add -A && git commit -m init"; exit 1; }
git checkout -B "stage-$N"

mkdir -p .session
PROMPT=$(sed -e "s/{N+1}/$NEXT/g" -e "s/{N}/$N/g" prompts/01-session-start.md)
printf "%s\n" "$PROMPT" > ".session/prompt-$N.md"
echo "Prompt saved to .session/prompt-$N.md"
echo "-----------------------------------------------"
echo "$PROMPT"
echo "-----------------------------------------------"

if command -v codex >/dev/null; then
  echo "Launching Codex (check 'codex --help' if flags changed). Use /status inside Codex to see your usage."
  codex "$PROMPT"
else
  echo "Codex CLI not found. Paste the prompt above into your coding agent while the repo is open."
fi
