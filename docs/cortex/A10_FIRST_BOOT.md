# Galaxy A10 first boot (Device B — Cortex)

This checklist is for a **rooted Galaxy A10 with LineageOS/Magisk**. It has
not been executed on a physical phone in this workspace. Treat every step as
unverified until you see it succeed on the device.

## 0. Preconditions

- Device A (primary): gateway, canonical `jarvis.db`, identity directory.
- Device B (A10): rooted, Magisk installed, `/data/adb/service.d` available,
  Wi-Fi or private Tailscale reachable from Device A.
- Both devices' clocks reasonably in sync.
- `cortexd` binary built for `aarch64-linux-android` (or
  `armv7-linux-androideabi`). Either download the CI artifact from the
  `release candidates` workflow (`project-x-android-arm-candidates`) or build
  with NDK r26d:
  ```sh
  export ANDROID_NDK_HOME=/path/to/android-ndk-r26d
  rustup target add aarch64-linux-android
  cargo build --release --locked --target aarch64-linux-android \
    -p jarvis-cortex --bin cortexd --bin cortex-bench
  ```
- A private key/identity directory prepared on a trusted host as in
  `docs/stage-11.md` (`node.der`, `key.der`, and after pairing `peer.der`).

## 1. Install the binary and boot service

```sh
adb push target/aarch64-linux-android/release/cortexd /data/local/tmp/cortexd
adb push target/aarch64-linux-android/release/cortex-bench /data/local/tmp/cortex-bench
adb shell
su
chmod 700 /data/local/tmp/cortexd
CORTEX_BIN=/data/local/tmp/cortexd sh /path/to/scripts/cortex-android-install.sh
```

The script:
- creates `/data/adb/jarvis-cortex` (fallback `/data/local/jarvis-cortex`),
  mode 700;
- installs `cortexd` mode 700;
- writes `cortex.env` mode 600 (`CORTEX_HOME`, `CORTEX_ADDR`, default
  `0.0.0.0:9844`);
- writes `/data/adb/service.d/jarvis-cortex.sh` that waits for
  `sys.boot_completed`, sleeps 20 s, then starts
  `cortexd extension --db .../cortex.db --graph .../graph.db --main .../main.db`.
  The `--main` database is only for workflow memory steps; canonical data stays
  on Device A.

Then copy identity files into the prefix with mode 600:

```sh
cp /data/local/tmp/node.der /data/local/tmp/key.der /data/adb/jarvis-cortex/
chmod 600 /data/adb/jarvis-cortex/node.der /data/adb/jarvis-cortex/key.der
```

## 2. Pair and test the peer channel

Run the existing Stage 11 pairing procedure from `docs/stage-11.md` so both
sides trust each other's certificates. Then check:

```sh
cortexd nodes pair <primary-private-ip>:9844
cortexd nodes test <cortex-private-ip>:9844
```

- Both commands must pass over Wi-Fi and over private Tailscale.
- Turn Wi-Fi and Tailscale off: `nodes test` must fail closed.
- Replace `peer.der` with a revoked certificate: the connection must be
  rejected.

Stop and restart the daemon manually while testing:

```sh
su -c 'pkill -f "cortexd extension"'
su -c 'cd /data/adb/jarvis-cortex && . ./cortex.env && ./cortexd extension \
  --db state/cortex.db --graph state/graph.db --main state/main.db 0.0.0.0:9844 \
  >> state/cortex.log 2>&1 &'
```

Check health:

```sh
cortexd health --db /data/adb/jarvis-cortex/state/cortex.db \
  --graph /data/adb/jarvis-cortex/state/graph.db
```

## 3. Configure Device A (gateway)

Set these in the gateway environment (not in a world-readable file):

```sh
export CORTEX_PEER_ADDR=<device-b-lan-or-tailscale-ip>:9844
export JARVIS_CORTEX_DIR=/data/adb/jarvis/identity
export JARVIS_CORTEX=1
export JARVIS_CORTEX_SYNC_SECONDS=30
export JARVIS_CORTEX_TICK_SECONDS=60
```

Optional, only after owner decision:

```sh
export JARVIS_CORTEX_AGENT_MODE=model       # opt in to model-driven agents on A
export JARVIS_CORTEX_AGENT_CONFIRM=1        # required for any model step
export JARVIS_CORTEX_LISTEN=0.0.0.0:9845     # Device A peer inference/embedding endpoint
```

On Device B, optional model/embedding sources (otherwise the deterministic
pipelines and honest capability errors apply):

```sh
# Local compatible endpoints on Device B:
CORTEX_MODEL_ENDPOINT=http://127.0.0.1:8080/v1/chat/completions
CORTEX_MODEL_NAME=<model>
CORTEX_EMBED_ENDPOINT=http://127.0.0.1:8081/v1/embeddings
CORTEX_EMBED_MODEL=<model>
# Or owner-approved peer inference through Device A:
# CORTEX_INFERENCE_PEER=<device-a-ip>:9845
# CORTEX_INFERENCE_DIR=/data/adb/jarvis-cortex
```

Peer inference and embedding are **off until the owner enables them** in the
gateway settings/route (`/v1/cortex/peer`); daily token quotas apply and vault
text is refused.

## 4. First-boot verification

- `GET /v1/cortex/status` on Device A shows `availability: live`.
- Save a fact on Device A; after one sync interval, query the graph from chat
  ("what projects am I working on" or a topic you stored) and see the answer
  with a source id.
- Create a vault value `JARVIS_CANARY_SECRET_7f3a91`; confirm it is absent from
  `graph.db`, `cortex.db`, logs, peer frames and context packets.
- Stop `cortexd`: Device A chat, local memory, reminders and rules still work
  without a long delay; status shows the peer offline/circuit open.
- Restart `cortexd`: incremental sync resumes without duplicates.
- Enable one proactive category and, with a Telegram owner paired, confirm the
  suggestion appears in `/v1/notifications`, in the dashboard inbox, and in
  Telegram; acknowledge it from the inbox and confirm it leaves the pending
  list. Without a paired owner, confirm it stays inbox-only.
- Run the 200-scenario evaluation on a host: `cargo run -p jarvis-gateway
  --bin cortex-eval` (200/200 expected; host-only).
- Run `cortex-bench --records 1000 --records 5000 --records 10000 --records
  50000` on the phone and record real RSS, latency, battery and thermal
  numbers. Do not copy host benchmark numbers as phone numbers.

## 5. Troubleshooting

| Symptom | Check |
|---|---|
| `cortexd` not running after reboot | `logcat`/`/data/adb/jarvis-cortex/state/cortex.log`; Magisk `service.d` executes only after boot completes. |
| Peer connection refused | `CORTEX_ADDR`/port, firewall, Wi-Fi/Tailscale reachability, `peer.der` mode 600 and pairing. |
| Status `offline` but chat works | Expected when Device B is down; check `/v1/cortex/status` for circuit breaker and last error. |
| Agent returns "not available" | Deterministic agents handle memory/planning/productivity/reflection/monitoring locally; knowledge graph/workflow need Device B; research needs `JARVIS_WEB_SEARCH_URL`. |
| Notifications missing | Proactive rules are off by default; check `/v1/cortex/proactive` settings, quiet hours (UTC), daily cap, snooze, and whether an owner is paired in Telegram. |
| Need to keep data while uninstalling | Copy `state/` aside first; the uninstall script removes the whole Cortex prefix. |

## 6. Rollback

- Stop Device B: `su -c 'pkill -f "cortexd extension"'` and remove
  `/data/adb/service.d/jarvis-cortex.sh`.
- On Device A, unset Cortex environment variables or set `JARVIS_CORTEX=0`;
  the gateway keeps working on the local path.
- Cortex databases are derived; delete `cortex.db` and `graph.db` and re-sync
  from Device A to rebuild.
- Canonical Device A data is unaffected by Cortex rollback; back up Device A
  with the existing backup path before upgrades.

## 7. Release-candidate archives (2026-12-23)

Local host-built archives (not committed; copy them to the phone):

- Primary: `dist/jarvis-0.1.0-{aarch64,armv7}.tar.zst`
- Cortex: `dist/jarvis-cortex-0.1.0-{aarch64,armv7}.tar.zst`
- Checksums: `dist/android-SHA256SUMS` (see [RELEASE_READINESS.md](RELEASE_READINESS.md)
  for the exact SHA-256 values).

Install order on rooted devices:

```sh
# Device A (Primary), after unpacking the Primary archive to /data/adb/jarvis
cd /data/adb/jarvis && sh install.sh
# Device B (Cortex), after unpacking the Cortex archive to /data/adb/jarvis-cortex
CORTEX_BIN=/data/adb/jarvis-cortex/cortexd sh scripts/cortex-android-install.sh
# or start manually:
. ./deploy/cortex/cortex.env.example   # copy to cortex.env and edit values
sh start-cortex.sh
```

Before first start, copy the three mode-600 pairing files (`node.der`,
`key.der`, `peer.der`) into the identity directory on each device (see
[DEPLOYMENT_GUIDE.md](DEPLOYMENT_GUIDE.md)). No `.gguf` model is in either
archive; copy a model separately only if local inference on the phone is wanted.
These archives were cross-compiled and validated on the host; they were **not**
installed on a physical Galaxy A10 in this pass.

## 8. Cloud-first mode (2026-12-24)

Standard Device A and Device B operation does **not** require R1, a GGUF file
or `llama-server`. The Primary archive is lightweight (no llama binaries or
local profile); the optional local inference add-on is a separate archive for
owners who explicitly want on-device R1 or local embedding. Setup asks for no
conversational model and treats embeddings/voice as optional.

Device A: add a cloud provider key through `jarvis providers` or dashboard
Providers, enable cloud, and keep `JARVIS_CORTEX_LISTEN` + `POST /v1/cortex/peer`
(`inference_enabled`/`embedding_enabled`) as in section 3. Device B: set only
`CORTEX_INFERENCE_PEER` and `CORTEX_INFERENCE_DIR`; never copy provider keys.
Agents are cloud-first through Device A by default and fall back to
deterministic tools if no provider is ready. Set `CORTEX_AGENT_MODE=deterministic`
for fully offline agents. Full details:
[CLOUD_FIRST_ARCHITECTURE.md](CLOUD_FIRST_ARCHITECTURE.md).

## 9. V1 final pass (2026-12-24)

- Start first-time setup with the role-first wizard. It is POSIX `sh` (no
  Bash needed) and is retained at `/data/adb/jarvis/current/setup-wizard.sh`
  (Primary) and `/data/adb/jarvis-cortex/setup-wizard.sh` (Cortex). In the
  repository run `sh tools/setup-wizard.sh`. It offers
  `1) X Core - Primary` and `2) X Cortex - Secondary`. The unified installer
  `sh unified-install.sh` asks the same role question when `--role` is absent,
  selects the ARM64 (`aarch64`) or ARMv7 (`armv7`) archive from the device ABI,
  and verifies `SHA256SUMS` when present.
- Primary installs use `release/install.sh`; rollback switches the `current`
  symlink to the previous `release-*` directory. Cortex installs keep the
  previous binary as `cortexd.prev` for rollback.
- Dashboard chat now streams incrementally over `/api/chat/stream` with a
  Cancel button; the Devices page shows both devices with stale/offline labels
  and authorized management actions. See [DEVICE_MANAGEMENT.md](DEVICE_MANAGEMENT.md)
  and [UNIFIED_DASHBOARD.md](UNIFIED_DASHBOARD.md).
- Cloud verification: `xcore verify-cloud` (non-billable checks) and
  `xcore verify-cloud --authorize` (explicit synthetic inference checks).
- Android archives were **not** rebuilt in that 2026-12-24 VM pass because
  the Android NDK, Rust Android targets and native engine outputs were absent.
  They were rebuilt in the 2026-12-25 deployment fix pass; see section 10.

## 10. Android deployment fix pass (2026-12-25)

- Both Android archives per ABI (Primary, Cortex, optional local inference)
  were rebuilt with NDK r26d. Required on-device tools are checked by the
  installer: `sh`, `zstd` (or `tar --zstd`/`-I zstd`), `tar`, `sha256sum`,
  `awk`, `sed`, `mktemp`, `cp`, `mv`, `chmod`, `ln`, `cat`, `rm`, `id`,
  `timeout`, `cut`, `stat`; `getprop` is optional (fallback `uname`).
- The setup wizard and Cortex installer are POSIX `sh`. The Primary wizard
  configures an installed package through the installed `jarvis` CLI and no
  longer needs `xcore.sh`; no source checkout is required.
- The unified installer prints permanent wizard paths and keeps the wizard in
  both roles across install, upgrade and rollback. `ci/unified-install-test.sh`
  runs actual install/configure/upgrade/rollback/restart/uninstall tests in
  isolated temporary roots for both roles. Physical A10 checks remain in
  section 4 and [HARDWARE_CHECKLIST.md](HARDWARE_CHECKLIST.md).
- Tool execution boundaries and the research web-search path are documented in
  [TOOL_EXECUTION.md](TOOL_EXECUTION.md).
