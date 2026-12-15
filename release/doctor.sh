#!/system/bin/sh
set -eu
report=$(sh "$1/probe.sh")
check() {
    if printf '%s' "$report" | grep -Eq "$2"; then
        echo "GREEN $1"
    else
        echo "${4:-AMBER} $1 — $3"
    fi
}
check A1 '"abi":"[^"]*arm64-v8a' 'Select armv7 for 32-bit userspace'
check A2 '"kernel":"4\.4[^"]*".*"cgroup":"[^"]* cgroup".*"pressure":null' 'Use MemAvailable and vmstat'
check A3 '"root":"Magisk".*"su":"(0|uid0)"' 'Check Magisk root grant'
check A4 '"exec_(tmp|adb)":"yes"' 'Try Termux private bin' RED
check A5 '"swaps":"[^"]*zram' 'Raise admission reserve'
check A6 '"tools":"[^"]*(tinyplay|termux-media-player)' 'Install Termux media player'
check A7 '"tools":"[^"]*(tinycap|termux-microphone-record)' 'Use Telegram voice notes'
check A8 '"keys":"[^"]*KEY_VOLUME' 'Use local API trigger'
check A9 '"cpu_parts":"[^"]*processor[[:space:]]*:[[:space:]]*6[^"]*0xd09[^"]*processor[[:space:]]*:[[:space:]]*7[^"]*0xd09' 'Disable pinning'
check A10 '"thermal":"[^"]*temp=[0-9]' 'Limit threads conservatively'
check A11 '"https":"reachable"' 'Set PROBE_URL to a trusted HTTPS endpoint or stay offline'
check A12 '"selinux":"Permissive"' 'Verify service execution under enforcing policy'
speed=$(printf '%s' "$report" | sed -n 's/.*"storage_mbps":"\([0-9]*\)\..*/\1/p')
if [ "${speed:-0}" -ge 40 ]; then echo 'GREEN A13'; else echo 'AMBER A13 — increase cold-start timeout'; fi
check A14 '"lan":"tcp-and-broadcast"' 'Pair by IP or test with PROBE_PEER and PROBE_PORT'
if timeout 15 "$1/jarvis-cli" doctor >/dev/null; then echo 'GREEN gateway'; else echo 'RED gateway — start jarvis serve'; fi
if command -v tinycap >/dev/null && command -v tinyplay >/dev/null && [ -x "$1/whisper" ] && [ -x "$1/espeak-ng" ] && [ -s models/whisper.bin ]; then
    echo "GREEN voice prerequisites"
else
    echo "AMBER voice — verify model, capture and playback with a local phrase"
fi
echo 'AMBER Telegram — verify bot pairing with a private round trip'
echo 'AMBER cloud — verify provider and consent before enabling'
echo 'AMBER Supabase — run selftest restore on a disposable node'
if timeout 15 "$1/jarvis-cli" nodes 2>/dev/null | grep -Eq '"online":[ ]*true'; then
    echo "GREEN cluster"
else
    echo "AMBER cluster — check paired nodes and failover"
fi
