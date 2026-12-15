# Stage 00 device registry

No A10 observations yet. Use live checks or reviewed probe data. A null result requires the conservative fallback.

| ID | Assumption | Probe | Fallback if false | Status |
|---|---|---|---|---|
| A1 | userspace ABI is arm64-v8a | `getprop ro.product.cpu.abilist`, `uname -m`, `file /system/bin/sh` | use the `armv7` build; lower token/s expectations; disable tier-2 model | unverified |
| A2 | kernel 4.4, cgroup v1, no PSI | `uname -r`, `ls /proc/pressure` | memory governor uses `MemAvailable` + `/proc/vmstat` only | unverified |
| A3 | Magisk root, `su` works | `su -c id` | run as unprivileged Termux user; skip affinity/oom/zram tuning; reduce guarantees | unverified |
| A4 | Binaries can execute from `/data/local/tmp` or `/data/adb/jarvis` | try exec | fall back to Termux `$PREFIX/bin` | unverified |
| A5 | zram available | `/sys/block/zram0`, `/proc/swaps` | no swap; stricter admission control | unverified |
| A6 | Audio playback via `tinyplay`/`tinyalsa` or `cmd media` | probe `/dev/snd/*`, `which tinyplay tinycap` | Termux:API `termux-media-player`; else Telegram-only voice replies | unverified |
| A7 | Audio capture via `tinycap` or Termux:API | same | else Telegram voice notes are the only voice input | unverified |
| A8 | Hardware key readable at `/dev/input/event*` (volume keys) | `getevent -lp` | trigger via Telegram command or local API only | unverified |
| A9 | Big cores are `cpu6-7` | parse `/proc/cpuinfo` `CPU part` (`0xd09`=A73, `0xd03`=A53) | no pinning; default thread count 4 | unverified |
| A10 | Thermal zones readable | `/sys/class/thermal/*` | disable thermal throttling logic; use conservative thread count | unverified |
| A11 | Internet reachability detectable | try DNS+HTTPS to a configurable list | treat as offline on failure | unverified |
| A12 | SELinux permissive or Magisk context permits exec/network | `getenforce`, run a test service | document failure; require `magisk --sqlite` policy patch step in install notes | unverified |
| A13 | Storage sustained read ≥ 40 MB/s | `dd` read test | longer cold-start budgets; keep warm TTL longer | unverified |
| A14 | Wi-Fi LAN between nodes allows UDP broadcast + TCP | cluster test | manual `jarvis join <ip> <code>` only | unverified |

## Collecting evidence

Run `sh tools/probe.sh` under Termux or an authorized root shell. It emits one object with bounded text fields or null. Lines use a pipe delimiter. Quotes and backslashes are replaced with underscores. The Android su check may request root. Temporary executable checks copy the system true binary into private temporary directories and remove them afterward. No policy changes are made.

- A1–A5 use ABI properties, kernel and cgroup information, root indicators, executable checks and swap nodes. UID 0 alone does not identify a root manager.
- A6–A10 use audio tools and nodes, input capabilities, CPU parts and topology, thermal and battery readings. Device presence alone cannot confirm operation.
- A11–A12 use SELinux mode, executable checks and optional HTTPS via curl. Set PROBE_URL to an approved public HTTPS endpoint without credentials. A service context still needs a device check.
- A13 reads up to 64 MiB from PROBE_FILE or the Android framework jar. storage_mbps is decimal MB/s and may reflect cache. A short or cached read cannot establish sustained speed.
- A14 requires an authorized isolated LAN with a TCP and UDP echo peer. Set PROBE_PEER to its IPv4 address and PROBE_PORT to its numeric port. This sends fixed test strings over TCP and UDP broadcast if nc supports it. Unsupported tools or inconclusive results leave the field null. No network tests run by default.
