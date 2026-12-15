#!/system/bin/sh
umask 077
cd /data/adb/jarvis || exit 1
export PATH="$PWD/current:$PATH"
export ESPEAK_DATA_PATH="$PWD/current/espeak-ng-data"
exec >/dev/null 2>&1
while :; do
    current/jarvis serve
    sleep 5
done &
sh current/watchdog.sh &
