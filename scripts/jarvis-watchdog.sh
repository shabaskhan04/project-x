#!/system/bin/sh
# Install once under Magisk service.d. Keep the directory root-owned, mode 0700.
umask 077
cd /data/adb/jarvis || exit 1
while :; do
    : > heartbeat || exit 1
    ./jarvisd services.toml heartbeat &
    child=$!
    previous=
    while kill -0 "$child" 2>/dev/null; do
        sleep 30
        current=$(cat heartbeat)
        if [ "$current" = "$previous" ]; then
            kill -TERM "$child" 2>/dev/null
            sleep 2
            kill -KILL "$child" 2>/dev/null
            break
        fi
        previous=$current
    done
    wait "$child"
    sleep 5
done
