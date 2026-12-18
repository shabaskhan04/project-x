# Project-X A10 test runbook, 9 January 2027

Use this runbook when the phone arrives. Nothing here is verified yet.
Record each result as **actual A10**. Do not use host or QEMU output as an
A10 result.

Keep every command in a private directory. Use synthetic data only.

## 0. Before you touch the phone

- [ ] Install the arm64 package, or the armv7 package if the ABI list says so.
- [ ] Check the archive SHA-256 against the trusted build output.
- [ ] Keep the previous release directory for rollback.

## 1. Identity and compatibility

```sh
adb shell getprop ro.product.cpu.abilist
adb shell uname -m
adb shell getprop ro.build.version.sdk
adb shell getprop ro.lineage.version
adb shell getenforce
adb shell su -c id
```

Record the ABI, the API level, the SELinux mode and the root method.
Choose the package: aarch64 for arm64-v8a, armv7 for armeabi-v7a.
Update [assumptions.md](assumptions.md) items A1 to A14 with the results.

## 2. Memory and storage

```sh
adb shell cat /proc/meminfo | head -5
adb shell cat /proc/swaps
adb shell df -h /data
```

Record available RAM after boot, swap use and free space.
Run `current/jarvis doctor` and record each line.

## 3. Service start

- [ ] Reboot. Confirm that the Magisk `service.d` script starts the gateway.
- [ ] Confirm that only one heavy process runs at a time.
- [ ] Confirm that the fallback path `/data/local/jarvis` works.
- [ ] Check idle drain over one hour with the screen off.
- [ ] Check that the wake lock is released after a command.

## 4. Memory and reminders

```sh
current/jarvis status
```

- [ ] Save a fact with a source. Recall it after a restart.
- [ ] Set a reminder two minutes ahead. Lock the screen.
- [ ] Turn on airplane mode.
- [ ] Confirm that the reminder fires while unplugged, screen off and offline.
- [ ] Reboot. Confirm that the reminder still shows as pending or as fired.

Delivery is separate from persistence. A row in SQLite does not prove a
notification. Record the notification you see.

## 5. Voice

- [ ] Record `getevent -t` for the button: down, repeat and up. Save one line.
- [ ] Set the button hold time to 700 ms. Check tap-to-toggle and barge-in.
- [ ] Measure button-to-first-word latency, warm and cold.
- [ ] Check the microphone gain and the 16 kHz mono format.
- [ ] Test the text fallback with the microphone disabled.
- [ ] Check heat and battery after ten voice turns.

## 6. App tools

- [ ] Connect the Calendar MCP fixture. Call one read tool.
- [ ] Create a calendar task:
      `current/jarvis task add calendar "Dentist" "tomorrow at 10:00"`.
- [ ] Check that the task is `waiting_approval` before any write.
- [ ] Approve it with `current/jarvis task ID approve`. Read the event back.
- [ ] Repeat with a denied approval. Confirm that no event is created.
- [ ] Drop the network after the write request. Confirm that X reports
      "unknown" and does not create a second event.
- [ ] Confirm that `current/jarvis tasks run` does not retry the unknown write.
- [ ] Check `current/jarvis doctor` service reachability with the network on
      and off.
- [ ] Configure read-only GitHub MCP if approved, run `current/jarvis mcp list
      github`, check `current/jarvis brief` starts paused, then run `current/jarvis brief resume` during the required setup.
- [ ] Run `current/jarvis brief resume` and `current/jarvis brief run` with a
      disposable calendar/GitHub source. Confirm a repeated run reports no new
      changes and `current/jarvis brief pause` stops the loop.
- [ ] Run the context packet request with a saved fact and confirm the vault
      value never appears.

## 7. Soak

Start the 24-hour soak only after sections 1 to 6 pass.

```sh
python3 ci/soak.py
```

Keep the phone on the charger. Check RSS trend, bounded logs, durable jobs
and one delivery per reminder. Record every number in [metrics.md](metrics.md).

## 8. Rollback

Stop both boot loops and the services. Point `current` at the old release.
Reboot. Confirm that the old version starts and the data is intact.
Never downgrade a live database. Restore a backup to a fresh path instead.
