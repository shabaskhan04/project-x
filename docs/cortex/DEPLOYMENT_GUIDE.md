# Cortex deployment guide — Device A (primary) and Device B (Cortex)

This guide gives exact commands for the two-device setup. Every command marked
"not yet run on a phone" still needs validation on the physical Galaxy A10
phones using [HARDWARE_CHECKLIST.md](HARDWARE_CHECKLIST.md). No command in this
guide opens a public port or Tailscale Funnel. Both devices only talk over the
private LAN or a private Tailscale network with mutual TLS.

## 1. Prerequisites

Device A (X Core, primary):
- Existing working X Core install (`xcore` launcher, `jarvis-gateway`,
  `jarvis.db`, dashboard). Migration 016 applies automatically when the gateway
  opens `jarvis.db`.
- Rust workspace built from this repository if you build locally.

Device B (X Cortex, secondary):
- Rooted Galaxy A10 with LineageOS 18.1 and Magisk.
- `cortexd` binary for `aarch64-linux-android` (or
  `armv7-linux-androideabi`).
- Rust Android targets and an Android NDK for the build host. In the current
  cloud VM this is blocked: `ANDROID_NDK_HOME` is unset and
  `aarch64-linux-android-clang` is missing. On a machine with the NDK:

```sh
export ANDROID_NDK_HOME=/path/to/android-ndk
rustup target add aarch64-linux-android armv7-linux-androideabi
cargo ndk -t arm64-v8a -t armeabi-v7a -o target/android/jniLibs \
  build --release -p jarvis-cortex --bin cortexd
```

Bundled SQLite and rustls avoid a system OpenSSL and system SQLite dependency.
No NDK build was completed in this VM; verify the result before installing.

## 2. Pair certificates (mutual TLS)

The existing Stage 11 pairing routine is unchanged. On each device generate
`node.der` and `key.der` (mode 600, directory mode 700). On the host helper
side:

```sh
openssl req -x509 -newkey ed25519 -nodes -subj /CN=jarvis.local \
  -addext subjectAltName=DNS:jarvis.local \
  -addext basicConstraints=critical,CA:FALSE \
  -keyout key.pem -outform DER -out node.der
openssl pkcs8 -topk8 -nocrypt -in key.pem -outform DER -out key.der
```

Exchange the public certificates and pin each peer as `peer.der` (mode 600) in
the identity directory. This is the same routine documented in
`docs/stage-11.md`; `cortexd nodes pair` and the gateway both read
`node.der`, `key.der`, `peer.der` from the identity directory.

## 3. Device B — install, start and boot service

Install as root. The installer creates `/data/adb/jarvis-cortex` (fallback
`/data/local/jarvis-cortex`) with mode 700, installs `cortexd` mode 700,
writes `cortex.env` mode 600 and a Magisk boot script
`/data/adb/service.d/jarvis-cortex.sh`. It was syntax-checked only; it was not
run on a phone.

```sh
su -c 'CORTEX_BIN=/data/local/tmp/cortexd sh scripts/cortex-android-install.sh'
```

Copy `node.der`, `key.der` and `peer.der` into
`/data/adb/jarvis-cortex/state/` (or your chosen identity directory) with mode
600.

Manual foreground start (for first test):

```sh
cd /data/adb/jarvis-cortex
su -c 'cortexd extension \
  --db /data/adb/jarvis-cortex/state/cortex.db \
  --graph /data/adb/jarvis-cortex/state/graph.db \
  --main /data/adb/jarvis-cortex/state/main.db \
  0.0.0.0:9844'
```

Notes:
- Bind to the private LAN or Tailscale address, not a public internet
  interface. Never use Tailscale Funnel for this port.
- `--main` is only used for workflow memory steps executed on Device B. The
  canonical primary database stays on Device A.
- The boot script waits for `sys.boot_completed`, sleeps 20 seconds, then starts
  `cortexd extension` with the same paths and logs to
  `/data/adb/jarvis-cortex/state/cortex.log`.
- Watchdog: the existing `scripts/jarvis-watchdog.sh` pattern can be extended
  to check `pidof cortexd` and restart it. This is not yet wired into the
  installer. Verify restart after reboot and after a killed process on the
  phone.

Local health check on Device B:

```sh
cortexd health --db /data/adb/jarvis-cortex/state/cortex.db \
  --graph /data/adb/jarvis-cortex/state/graph.db
```

## 4. Private connectivity

Use one of these, in order of preference:

1. Home Wi-Fi LAN address (for example `192.168.1.50:9844`).
2. Private Tailscale address (for example `100.64.0.10:9844`). Install
   Tailscale on both phones, join the same tailnet, do not enable Funnel. Device
   A ships no public listener.
3. A manually configured private IPv4 route.

Verify from Device B side (and vice versa) with the existing peer check:

```sh
cortexd nodes pair <primary-private-ip>:9844
cortexd nodes test <cortex-private-ip>:9844
```

`nodes test` must fail closed when Wi-Fi and Tailscale are both off, and a
revoked `peer.der` must be rejected.

## 5. Device A — configure and start the gateway

Set environment variables for the gateway process (not in a world-readable
file; keep secrets out):

```sh
export CORTEX_PEER_ADDR=192.168.1.50:9844        # Device B LAN address
# export CORTEX_PEER_ADDR=100.64.0.10:9844       # or private Tailscale
export JARVIS_CORTEX_DIR=/data/adb/jarvis/identity   # identity directory
export JARVIS_CORTEX=1                            # set 0/off/false to disable
export JARVIS_CORTEX_SYNC_SECONDS=30              # background sync interval
export JARVIS_CORTEX_TICK_SECONDS=60              # workflow/proactive tick
export JARVIS_CORTEX_AGENT_CONFIRM=1              # owner opt-in for cloud model steps
```

Start the existing gateway as usual (for example `xcore start`, or the
gateway binary with the existing data directory). `JARVIS_CORTEX_ADDR` is also
accepted as an alias for `CORTEX_PEER_ADDR`.

What happens after start:
- `cortex-sync` pushes pending `cortex_changes` records in batches of 32 on
  each interval; the cursor is stored in the gateway state table
  `cortex_client`. Offline changes accumulate in the feed and sync after
  reconnect.
- On the slow tick, Device A calls `workflow.tick` then
  `proactive.configure {tick:true}`.
- Chat requests that match a Cortex intent use the graph or an agent; simple
  commands, reminders, vault and memory hits never call Cortex. If Device B is
  off or the circuit breaker is open, the local path runs.

Check the connection from Device A:

```sh
curl -s -H "Authorization: Bearer $TOKEN" http://127.0.0.1:8765/v1/cortex/status
```

`availability` must be `live`. The response also includes `cortex.status`,
health, capabilities and routing information. A manual catch-up sync:

```sh
curl -s -X POST -H "Authorization: Bearer $TOKEN" \
  http://127.0.0.1:8765/v1/cortex/sync
```

The dashboard uses the same routes through `/api/direct`.

## 6. Verification commands

Host (no phone):

```sh
. "$HOME/.cargo/env"
cargo test -p jarvis-gateway --test cortex_e2e
cargo test --workspace --no-fail-fast
cd dashboard && npx tsc --noEmit && npm run build
```

Device A chat smoke tests (after pairing):
- "what projects am I working on" -> graph answer with source ids or an honest
  no-record answer.
- "why did I decide <topic>" -> recorded reason, or "I have no decision record".
- Stop Device B; repeat a normal command and memory recall; both must still
  work with no long delay.

## 7. Upgrade, rollback and clean shutdown

Clean shutdown:
```sh
# On Device B
su -c 'pkill -f "cortexd extension"'
```
Stop Device A gateway first if you want to avoid failed sync attempts during
maintenance.

Upgrade:
1. Back up Device A with the existing backup path.
2. Stop Device B `cortexd`; copy `cortex.db` and `graph.db` aside while stopped.
3. Install the new `cortexd` binary and start it. `cortex.db` and `graph.db`
   schema changes are additive.
4. Run `cortexd health`, then `POST /v1/cortex/sync` on Device A, then a graph
   query smoke test.

Rollback:
1. Stop both devices' new services.
2. Restore the previous gateway binary and, if the old binary cannot read
   schema 16, the previous `jarvis.db` backup. Do not hand-edit
   `user_version` on a live database.
3. Cortex databases are derived; they can be deleted and rebuilt with
   `cortexd sync --rebuild` or a resync from Device A.
4. Start the old gateway; confirm chat works without Cortex.

## 8. Uninstall

Device B uninstall currently removes the service, identity and databases:

```sh
su -c 'sh scripts/cortex-android-install.sh uninstall'
```

That deletes user data in `/data/adb/jarvis-cortex`. If you want to keep user
data, copy `state/` aside first or run only:

```sh
su -c 'rm -f /data/adb/service.d/jarvis-cortex.sh && pkill -f "cortexd extension"'
```

Device A uninstall is the existing X Core uninstall; no Cortex canonical data
exists. `cortex_changes` is a rebuildable device-local table inside `jarvis.db`.

## 9. Host-only developer commands

Build and benchmark on a Linux host:

```sh
cargo build --release -p jarvis-cortex --bin cortexd --bin cortex-bench
./target/release/cortex-bench --records 1000 --records 5000 --records 10000
./target/release/cortex-bench --records 50000
./target/release/cortex-bench --records 100000
```

Run `cortexd` locally on two directories for protocol tests:

```sh
cortexd extension --db /tmp/cortex/cortex.db --graph /tmp/cortex/graph.db \
  --main /tmp/cortex/main.db 127.0.0.1:9844
```

These host commands are not a substitute for phone validation.

## 10. Production readiness additions (2026-12-22)

- **Deterministic agents are the default.** All eight built-in agents run on
  Device A without a model. To use model-driven agent steps, set
  `JARVIS_CORTEX_AGENT_MODE=model` and `JARVIS_CORTEX_AGENT_CONFIRM=1`; no
  provider is called without the opt-in.
- **Research tool.** On Device A set `JARVIS_WEB_SEARCH_URL` to an https JSON
  endpoint (returning a list or `{results:[...]}` with `title`, `url`,
  `content`/`snippet`); loopback http is also accepted. Device A `web.search`
  and `web.read` run there (`web.read` refuses private/local/credentialed URLs
  and marks text untrusted). Device B only accepts a loopback http search
  proxy (`http://127.0.0.1:<port>`) and `web.read` is not available there.
  Without configuration, research/web.search return an honest configuration
  error. Chat research tries Device B first and falls back to the same agent
  on Device A. Exact tool ownership is in [TOOL_EXECUTION.md](TOOL_EXECUTION.md).
- **Owner-gated peer inference/embedding.** On Device A set
  `JARVIS_CORTEX_LISTEN=<bind-addr>` to expose the peer endpoint, then enable
  inference/embedding through `POST /v1/cortex/peer` (default off, daily token
  quota, vault refusal, cancellation). On Device B set
  `CORTEX_INFERENCE_PEER=<device-a-addr>` and `CORTEX_INFERENCE_DIR`; never copy
  cloud credentials to Device B.
- **Device B local model/embedding endpoints.** `CORTEX_MODEL_ENDPOINT`,
  `CORTEX_MODEL_NAME`, `CORTEX_EMBED_ENDPOINT`, `CORTEX_EMBED_MODEL`. If absent,
  model operations fail honestly.
- **Free-only routing.** `POST /v1/routing {"mode":"free_only"}` restricts
  cloud providers to free-cost or loopback entries; paid providers are never
  selected silently.
- **Notification delivery.** The tick records proactive/workflow notices in the
  durable gateway inbox. Telegram messages are queued only when an owner is
  paired; clients read `GET /v1/notifications` and call
  `POST /v1/notifications/ack {"id":N}` or `{"all":true}`. Quiet hours,
  snooze, daily caps, duplicate windows and categories are enforced by Cortex
  settings under `/v1/cortex/proactive`.
- **Evaluation and readiness.** Run `cargo run -p jarvis-gateway --bin
  cortex-eval` for the 200-scenario host evaluation; see
  [RELEASE_READINESS.md](RELEASE_READINESS.md) and
  [A10_FIRST_BOOT.md](A10_FIRST_BOOT.md) before a device rollout.
- **Android artifacts in this pass.** This VM had no NDK, so no local Android
  build was produced. Use the `release-candidates` CI workflow (artifact
  `project-x-android-arm-candidates`) or build `cortexd` with NDK r26d as shown
  in [A10_FIRST_BOOT.md](A10_FIRST_BOOT.md).

## Release-candidate artifacts and verification (2026-12-23)

Host-built release candidates are in `dist/`:

| Artifact | Contents |
|---|---|
| `jarvis-0.1.0-aarch64.tar.zst`, `jarvis-0.1.0-armv7.tar.zst` | Primary (`jarvis-cli`, `jarvisd`, llama-server, llama-embedding, whisper, espeak-ng, espeak-ng-data, release scripts/configs, docs, examples, manifest/checksums) |
| `jarvis-cortex-0.1.0-aarch64.tar.zst`, `jarvis-cortex-0.1.0-armv7.tar.zst` | Cortex (`cortexd`, `cortex-bench`, `start-cortex.sh`, install script, env examples, docs, manifest/checksums) |

Checksums are in `dist/android-SHA256SUMS` and
[RELEASE_READINESS.md](RELEASE_READINESS.md). Verify with `sha256sum -c` and
`sha256sum -c SHA256SUMS` inside each unpacked archive. `ci/release.sh`
validates checksums, manifest equality, executable bits, ELF machine and
absence of model files.

Pairing, Tailscale and provider setup are summarized in
[RELEASE_READINESS.md](RELEASE_READINESS.md). Live real-model verification used
local R1 (`127.0.0.1:18094` chat, `127.0.0.1:18095` embeddings); cloud providers
were not called.

## Cloud-first deployment update (2026-12-24)

Standard Android deployment no longer requires local conversational inference:

| Archive | Contents |
|---|---|
| `jarvis-0.1.0-<arch>.tar.zst` (Primary) | Gateway/CLI, whisper, espeak-ng, speech data, configs, docs. No `llama-server`, `llama-embedding` or local profile. |
| `jarvis-cortex-0.1.0-<arch>.tar.zst` (Cortex) | `cortexd`, `cortex-bench`, start/install scripts, env examples, docs. |
| `jarvis-local-inference-0.1.0-<arch>.tar.zst` (optional add-on) | `llama-server`, `llama-embedding`, `profiles/s1.toml`, `fetch-models`, license, README. No model file. |

On Device A, configure at least one cloud provider (dashboard Providers page or
`jarvis providers add ... --key`), set `cost` only after verifying entitlement,
enable cloud (`jarvis cloud on`), and choose routing (`automatic` is
cloud-first; `free_only` uses only verified free providers). Keep the Device A
gateway listening for peer inference (`JARVIS_CORTEX_LISTEN`) and enable
`inference_enabled` / `embedding_enabled` through `POST /v1/cortex/peer`.

On Device B set `CORTEX_INFERENCE_PEER=<device-a-ip>:9845` and
`CORTEX_INFERENCE_DIR=<identity-dir>`. Agents use Device A cloud-first by
default and fall back to deterministic pipelines; `CORTEX_AGENT_MODE=deterministic`
forces offline deterministic agents. Do not put provider keys on Device B.
Copy only the pairing files (`node.der`, `key.der`, `peer.der`) with mode 600.

Existing host R1 test settings (`CORTEX_MODEL_ENDPOINT`/`CORTEX_EMBED_ENDPOINT`)
still work with the optional add-on; local embeddings can use the add-on or an
authorized cloud embedding endpoint, with keyword search as fallback. Setup no
longer requires embedding or Whisper model files. Details:
[CLOUD_FIRST_ARCHITECTURE.md](CLOUD_FIRST_ARCHITECTURE.md).
