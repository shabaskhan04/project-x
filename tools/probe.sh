#!/bin/sh
# Only emit printable ASCII. Missing utilities and unreadable nodes yield null.
exec 2>/dev/null
export LC_ALL=C
sep=
field() {
    key=$1
    shift
    value=$("$@" | head -c 16384 | tr '\n' '|' | tr -cd ' -~' | tr '"\\' '__')
    value=${value%|}
    printf '%s"%s":' "$sep" "$key"
    sep=,
    if [ -n "$value" ]; then printf '"%s"' "$value"; else printf null; fi
}
nodes() {
    for node do
        [ -r "$node" ] || continue
        printf '%s=' "$node"
        head -c 256 "$node"
    done
}
try_exec() (
    [ -x /system/bin/true ] || exit
    dir=$(mktemp -d "$1/.probe.XXXXXX") || exit
    trap 'rm -f "$dir/test"; rmdir "$dir"' EXIT
    cp /system/bin/true "$dir/test" && chmod 700 "$dir/test" || exit
    if "$dir/test"; then echo yes; else echo no; fi
)
speed() {
    file=${PROBE_FILE:-/system/framework/framework.jar}
    [ -f "$file" ] || return
    start=$(cut -d' ' -f1 /proc/uptime)
    bytes=$(timeout 8 dd if="$file" bs=1048576 count=64 | wc -c)
    end=$(cut -d' ' -f1 /proc/uptime)
    awk -v n="$bytes" -v a="$start" -v b="$end" 'BEGIN{if(n>0 && a>0 && b>a) printf "%.2f",n/1000000/(b-a)}'
}
https() {
    case ${PROBE_URL:-} in
        https://*) curl -q -fsSI --max-time 5 -o /dev/null "$PROBE_URL" && echo reachable;;
    esac
}
# Optional cooperating echo server on the same port for TCP and UDP.
lan() {
    peer=${PROBE_PEER:-}
    port=${PROBE_PORT:-}
    case $peer in ''|*[!0-9.]*) return;; esac
    case $port in ''|*[!0-9]*) return;; esac
    [ "$port" -gt 0 ] && [ "$port" -le 65535 ] || return
    tcp=$(printf jarvis-tcp | timeout 3 nc -w 2 "$peer" "$port" | head -c 11)
    [ "$tcp" = jarvis-tcp ] || return
    udp=$(printf jarvis-udp | timeout 3 nc -u -b -w 2 255.255.255.255 "$port" | head -c 11)
    [ "$udp" = jarvis-udp ] && echo tcp-and-broadcast
}
audio_tools() {
    for tool in tinyplay tinycap cmd termux-media-player termux-microphone-record; do
        command -v "$tool"
    done
}
root_type() {
    if command -v magisk >/dev/null; then echo Magisk
    elif [ "$(id -u)" = 0 ]; then echo uid0; fi
}
check_su() {
    if [ "$(id -u)" = 0 ]; then echo uid0
    elif command -v getprop >/dev/null; then timeout 5 su -c 'id -u' </dev/null; fi
}
printf '{'
field abi getprop ro.product.cpu.abilist
field machine uname -m
field shell file -L /system/bin/sh
field kernel uname -r
field cgroup awk '$3~/^cgroup/{print $2,$3}' /proc/mounts
field pressure ls /proc/pressure
field meminfo cat /proc/meminfo
field zram nodes /sys/block/zram*/disksize
field swaps cat /proc/swaps
field selinux getenforce
field root root_type
field su check_su
field exec_tmp try_exec /data/local/tmp
field exec_adb try_exec /data/adb/jarvis
field cpu_parts grep -E '^(processor|CPU part)[[:space:]]*:' /proc/cpuinfo
field clusters nodes /sys/devices/system/cpu/cpu*/topology/core_siblings_list /sys/devices/system/cpu/cpufreq/policy*/related_cpus
field thermal nodes /sys/class/thermal/thermal_zone*/type /sys/class/thermal/thermal_zone*/temp
field battery nodes /sys/class/power_supply/*/capacity /sys/class/power_supply/*/temp /sys/class/power_supply/*/status
field inputs grep -E '^(N:|H:|B: KEY=)' /proc/bus/input/devices
field keys timeout 5 getevent -lp
field audio ls /dev/snd
field tools audio_tools
field storage_mbps speed
field https https
field lan lan
field mounts awk '{print $2,$3}' /proc/mounts
field free df -k /data /
printf '}\n'
