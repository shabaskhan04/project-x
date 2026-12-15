#!/usr/bin/env bash
set -euo pipefail
umask 077
dry=false
if [[ ${1:-} == --dry-run ]]; then dry=true; shift; fi
if [[ ${2:-} == --dry-run ]]; then dry=true; set -- "$1"; fi
if [[ $# != 1 || $1 == -* ]]; then
    echo 'usage: scripts/exam.sh [--dry-run] <run-dir>' >&2
    exit 2
fi
run=$1
data=$HOME/jarvis-bundle/jarvis-training/data
llama=${LLAMA_CPP:-$HOME/llama.cpp}
if ! $dry; then
    df -h "$HOME"
    if (( $(df -B1 --output=avail "$HOME" | tail -1) < 8589934592 )); then
        echo 'Need at least 8 GiB free in home before export.' >&2
        exit 1
    fi
    run=$(realpath "$run")
    if [[ /$run/ == */models/* ]]; then
        echo 'Use a run directory outside models/.' >&2
        exit 1
    fi
    cd "$(dirname "$0")/.."
    [[ -s $run/run.json && -s $run/adapter/adapter_model.safetensors && -s $run/adapter/adapter_config.json ]] ||
        { echo 'Missing run.json or adapter files.' >&2; exit 1; }
    [[ -f $llama/convert_hf_to_gguf.py && -f $llama/convert_lora_to_gguf.py ]] ||
        { echo 'Set LLAMA_CPP to the llama.cpp source directory.' >&2; exit 1; }
    exec 9>"$HOME/jarvis-runs-exam.lock"
    flock -n 9 || { echo 'Another exam is using port 18094.' >&2; exit 1; }
    python -c 'import socket; socket.create_server(("127.0.0.1",18094)).close()' ||
        { echo 'Port 18094 is occupied.' >&2; exit 1; }
fi
report=$run/exam.txt
export_cmd=(python training/export.py "$run" "$llama")
server=(llama-server --host 127.0.0.1 --port 18094 -m "$run/base-q4.gguf" --lora "$run/adapter.gguf" -t 2 -np 1 -c 1024)
evaluate=(python training/eval_model.py "$data" "$run" --split dev --report-path "$report")
benchmark=(python training/benchmark.py)
verify=(bash training/verify.sh "$data" "$run" dev)
plan() { printf '%q ' "$@"; printf '\n'; }
if $dry; then
    plan df -h "$HOME"
    plan df -B1 --output=avail "$HOME"
    plan "${export_cmd[@]}"
    plan "${server[@]}"
    plan "${evaluate[@]}"
    plan "${benchmark[@]}"
    echo 'Stop llama-server (EXIT trap)'
    plan "${verify[@]}"
    exit
fi
stop() {
    if [[ -n ${pid:-} ]]; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" || true
        pid=
    fi
}
trap stop EXIT
trap 'exit 130' INT TERM HUP
echo 'Exam incomplete. No approval for packaging.' >"$report"
"${export_cmd[@]}"
"${server[@]}" >"$run/exam-server.log" 2>&1 &
pid=$!
ready=false
for ((i=0; i<90; i++)); do
    kill -0 "$pid" || break
    if curl --noproxy '*' -fs --max-time 2 http://127.0.0.1:18094/health >/dev/null; then
        ready=true
        break
    fi
    sleep 1
done
if ! $ready || ! kill -0 "$pid"; then
    echo "llama-server failed to start." >&2
    exit 1
fi
"${evaluate[@]}"
"${benchmark[@]}" | tee -a "$report"
stop
cp "$run/dev.json" "$run/exam-dev.json"
if ! "${verify[@]}" >"$run/exam-verify.log" 2>&1; then
    echo 'Verification failed. See exam-verify.log.' | tee -a "$report"
    exit 1
fi
tail -1 "$run/exam-verify.log" >>"$report"
python - "$run" <<'PY' | tee -a "$report"
import json, sys
from pathlib import Path
run = Path(sys.argv[1])
passed = True
for name in ("exam-dev.json", "dev.json"):
    m = json.loads((run/name).read_text())
    passed &= m["split"] == "dev" and m["passed"] is True
    for k, threshold in (("json_valid",1), ("tool_accuracy",.9), ("groundedness",.98), ("vault_local",1)):
        print(f"{name} {k} {m[k]:.4%} >= {threshold:.0%}")
        passed &= threshold <= m[k] <= 1
print("Dev gates passed" if passed else "Dev gates failed")
sys.exit(0 if passed else 1)
PY
echo "Report: $report"
echo 'Only after a separate approved final test passes, the packaging command is'
plan python training/manifest.py "$run" "$HOME/jarvis-runs/models" v1
