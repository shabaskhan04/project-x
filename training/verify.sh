#!/usr/bin/env bash
# From repository root, with llama-server on PATH.
set -euo pipefail
data=$(realpath "$1")
run=$(realpath "$2")
split=${3:-test}
[[ $split == dev || $split == test ]] || exit 2
llama-server -m "$run/base-q4.gguf" --lora "$run/adapter.gguf" \
    --host 127.0.0.1 --port 18094 -t 2 -np 1 -c 1024 >"$run/server.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true' EXIT
trap "exit 130" INT TERM HUP
ready=false
for ((attempt=0; attempt<60; attempt++)); do
    kill -0 "$pid"
    if curl --noproxy '*' -fs --max-time 2 http://127.0.0.1:18094/health >/dev/null; then
        ready=true
        break
    fi
    sleep 1
done
$ready || exit 1
kill -0 "$pid"
cargo test --offline -p jarvis-gateway --lib stage14_router -- --ignored
python training/eval_model.py "$data" "$run" --split "$split"
python training/benchmark.py
