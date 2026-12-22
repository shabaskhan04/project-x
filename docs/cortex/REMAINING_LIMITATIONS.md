# Remaining limitations

Current as of the production readiness pass on 2026-12-22 (after Phases 0–10).
Anything listed here is not complete. Nothing here is hidden from
[RELEASE_READINESS.md](RELEASE_READINESS.md) or
[INTELLIGENCE_EVALUATION.md](INTELLIGENCE_EVALUATION.md).

## Gateway and assistant pipeline

- **File-backed sessions only for detached execution.** HTTP/Telegram/voice
  and background loops use detached per-request gateway sessions (own SQLite
  connections, shared provider runtime) on file-backed databases. In-memory
  (`:memory:`) test gateways keep a per-gateway lock; this is not a production
  configuration.
- **Remote enrichment is sequential.** The local brain answer runs first;
  Cortex is queried only after a local miss or for matched intents.
- **Cortex is not used for every eligible request.** Only deterministic intent
  shapes (decisions, projects, commitments, connections, schedule, research,
  review, summary) call Cortex.
- **Distributed task queue integration is partial.** Agents run remotely on
  Device B or deterministically on Device A; cross-device placement inside
  worker leases/tasks queue is not implemented.
- **Chat-started agent runs have no cancel control from chat.** `/v1/cortex/agent/cancel`
  and the dashboard cancel button are API-only.

## Model, embedding and tools

- **Deterministic agents are the default.** All eight agents complete real
  evidence-backed tasks without a model. Model-driven reasoning requires
  `JARVIS_CORTEX_AGENT_MODE=model` plus `JARVIS_CORTEX_AGENT_CONFIRM=1`; no
  live provider was called in this pass.
- **Device B needs explicit model configuration.** `cortexd` reads
  `CORTEX_MODEL_ENDPOINT`/`CORTEX_MODEL_NAME` and
  `CORTEX_EMBED_ENDPOINT`/`CORTEX_EMBED_MODEL` for local compatible endpoints,
  or `CORTEX_INFERENCE_PEER` for owner-approved peer inference through Device
  A. Without them, model/embedding operations fail honestly. Live inference
  and embedding quality/latency on Device B are unverified.
- **Peer inference/embedding is off by default.** The owner must enable it
  through `/v1/cortex/peer`; daily token quotas, per-call cancellation and
  vault/secret refusal apply, and requests are never forwarded onward to
  Cortex. Only unit tests cover this path; no live two-device model call was
  made.
- **Local llama.cpp/Whisper engines on Device B** are not started or managed
  by `cortexd`; the host expects an already-running compatible endpoint.
- **Web research needs configuration.** `research`/`web.search` require
  `JARVIS_WEB_SEARCH_URL` (https JSON endpoint, or loopback http for local
  use). `web.read` refuses private/local hosts, credentials and non-text
  content and marks fetched text untrusted; redirects are not re-validated
  against private IPs after the initial DNS check.
- **MCP tools inside agents/workflows** go through the host callback.
  `mcp.call` in the agent registry deliberately returns an honest "not
  exposed" error; MCP tools are not granted to agents.
- **No shell or vault tool for agents.** Registered tools are scoped
  (`memory.*`, `graph.*`, `tasks.*`, `planning.plan`, `calendar.list`,
  `service.status`, `job.status`, `workflow.*`, `web.search`, `web.read`,
  `mcp.call`); agent definitions still enforce their own allowlists, and
  external tools are never auto-approved.

## Proactive, notifications and workflows

- **Android client polling is not implemented in this repository.** The
  gateway exposes `/v1/notifications` and `/v1/notifications/ack` and the
  Telegram outbox queues to a paired owner; an Android UI client must poll and
  acknowledge. The on-phone notification UI flow is unverified.
- **Quiet hours and schedules use UTC.** Local-time-zone scheduling is not
  implemented.
- **Scheduler is a fixed slow tick**, not event-driven per mutation. Event
  triggers exist inside the workflow engine, but the gateway does not dispatch
  them immediately on each memory change.
- **Workflow builder is a validated JSON editor**, not a drag-and-drop node
  canvas.
- **Noise limits:** proactive suggestions are bounded by Cortex per-day caps
  and duplicate windows, and the Telegram outbox holds at most 256 messages.

## Dashboard

- **Browser interaction tests did not run.** Chromium cannot launch on this
  VM because `libglib-2.0.so.0` is missing. `npx tsc --noEmit` passes; the new
  notification inbox and other Cortex screens were not viewed in a browser.
- **No visual workflow canvas**, separate contradiction management screen, or
  per-node workflow form.
- **No provider/token/resource monitoring panels** specific to Cortex; existing
  Telemetry/Control pages cover the gateway side.

## Android and hardware

- **No Android build was produced in this VM.** `ANDROID_NDK_HOME` is unset and
  `aarch64-linux-android-clang` is missing. The CI workflows
  (`.github/workflows/ci.yml`, `.github/workflows/release-candidates.yml`)
  define NDK r26d builds/checks and artifact upload, and
  `scripts/cortex-android-install.sh` passes `bash -n`, but neither has been
  run/verified from this workspace. Do not claim an Android artifact exists
  until CI succeeds.
- **`cortexd` local NDK build is unverified**, although the source compiles and
  tests on host and the workflow includes it in the release-candidate job.
- **No `xcore start --mode cortex` or Device B configuration wizard.** Device B
  runs `cortexd extension` manually or through the Magisk boot script.
- **Installer cleanup differs from the request.** `scripts/cortex-android-install.sh
  uninstall` deletes the Cortex prefix including databases; copy `state/` aside
  or remove only the service script to keep data.
- **No watchdog for `cortexd`.**
- **Termux fallback is not verified.** The installer targets rooted `/data/adb`
  or `/data/local`.
- **No physical Galaxy A10 validation.** Boot survival, SELinux, mTLS on the
  phone, battery/thermal behaviour, 24-hour soak and phone benchmarks are
  unverified and not claimed. Follow [A10_FIRST_BOOT.md](A10_FIRST_BOOT.md).

## Benchmarks

- All numbers are Linux x86_64 release-host numbers with synthetic data; they
  are not phone measurements.
- The synthetic generator reuses 500 entities and 50 keys, so only 500 live
  facts exist in the graph at every size; larger sizes test history-edge
  volume, canonical inserts and sync cost.
- `context_packet_items` is 0 because the synthetic query did not match the
  generated values; build latency is real, content quality is not measured.
- "Semantic path" uses `FakeEmbedder`; it does not measure a real embedding
  model.
- Agent execution overhead, workflow overhead, live model latency, network
  delay and disconnect timing are not separate benchmark numbers; disconnect/
  reconnect is covered functionally by the two-process E2E test.
- Idle/peak RSS are process snapshots (`VmRSS`), not continuous peak tracking.
- The 100,000-record sync now completes on host (`complete:true`, 110.17 s
  sync, 100,000 relationships); see [BENCHMARK_RESULTS.md](BENCHMARK_RESULTS.md).

## Known correctness limits inherited from earlier passes

- `graph.db` has no schema version table; upgrades rely on additive
  `create ... if not exists`.
- Deterministic extraction covers a limited set of first-person patterns;
  complex statements are skipped unless an approved model step is used.
- Superseded decision rows are not replayed as history during rebuild.
- The agent orchestrator is sequential; parallel subtasks are not enabled.

## Verification tools

- `cargo deny check` passed in this pass.
- `cargo audit` ran and exited 0: no vulnerabilities in 165 locked crates, but
  9 allowed warnings (RUSTSEC-2026-0574…0582, transitive unsound/race
  advisories) remain for owner review. `TEST_RESULTS.md` records the details.
- Full `scripts/check.sh` was not run end to end; individual steps are
  reported in `TEST_RESULTS.md`.
