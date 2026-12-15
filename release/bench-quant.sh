#!/system/bin/sh
# Use a disposable, private test node with other engines stopped.
set -eu
umask 077
bin=$(cd "$(dirname "$0")" && pwd -P)
command -v curl >/dev/null
command -v timeout >/dev/null
pid=
stop() {
    if [ -n "$pid" ]; then
        kill "$pid" 2>/dev/null || :
        wait "$pid" || :
        pid=
    fi
}
trap stop EXIT
for quant in Q4_K_M Q4_0 Q5_K_M; do
    model=models/$quant.gguf
    test -s "$model"
    for threads in 2 4 6; do
        awk '/^MemAvailable:/ {ok=$2>700000} END {exit !ok}' /proc/meminfo
        "$bin/llama-server" -m "$model" -t "$threads" -c 2048 -np 1 \
            --host 127.0.0.1 --port 18094 >/dev/null 2>&1 &
        pid=$!
        i=0
        until curl -q -fs --max-time 2 http://127.0.0.1:18094/health >/dev/null; do
            kill -0 "$pid"
            i=$((i+1))
            [ "$i" -lt 120 ] || exit 1
            sleep 1
        done
        for trial in 1 2 3; do
            kill -0 "$pid"
            result=$(curl -q -fs --max-time 180 --max-filesize 32768 \
                -H 'Content-Type: application/json' \
                -d '{"prompt":"List the months of the year in order.","n_predict":32,"temperature":0,"cache_prompt":false}' \
                http://127.0.0.1:18094/completion)
            rate=$(printf '%s' "$result" | sed -n 's/.*"predicted_per_second":[ ]*\([0-9.]*\).*/\1/p')
            test -n "$rate"
            peak=$(awk '/VmHWM:/ {print $2}' "/proc/$pid/status")
            printf '%s threads=%d trial=%d tokens_s=%s peak_kib=%s\n' "$quant" "$threads" "$trial" "$rate" "$peak"
        done
        stop
    done
done
