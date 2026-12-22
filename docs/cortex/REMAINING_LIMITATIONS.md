# Remaining limitations

This list is current as of the second implementation pass on 2026-12-22.
Anything listed here is not complete. Nothing in this list was hidden from the
feature classification in [INTEGRATION_REPORT.md](INTEGRATION_REPORT.md).

## Gateway and assistant pipeline

- **Global gateway mutex across remote calls.** `jarvis-gateway` uses one
  `Arc<Mutex<Gateway>>`. `handle()` holds that mutex while `dispatch()` runs,
  including `cortex_answer()` and `/v1/cortex/*` handler calls. Remote Cortex
  calls are bounded (one attempt, short deadline, circuit breaker), but they
  are not executed outside the mutex. The existing cloud call path has the same
  property. A full split of gateway state to release the mutex across network
  calls is still required.
- **Remote enrichment is sequential, not concurrent.** The local brain answer
  runs first; Cortex is queried only after a local miss or for matched intents.
  Local retrieval and remote enrichment do not run in parallel.
- **Cortex is not used for every eligible request.** Only deterministic intent
  shapes (decisions, projects, commitments, connections, schedule, research,
  review, summary) call Cortex. General enrichment of arbitrary prompts is not
  automatic.
- **Distributed task queue integration is partial.** Agent execution can run
  remotely on Device B or locally on Device A with fallback. Cross-device
  placement inside the existing worker leases/tasks queue is not implemented.
- **Cancellation is API-only for agents.** `/v1/cortex/agent/cancel` calls the
  remote cancel operation. Chat-started agent runs have no cancel control from
  the chat channel.

## Model, embedding and tools

- **No default model on Device B.** `cortexd`'s built-in host has no model or
  embedding provider. `agent.execute`, `embedding.generate` and model steps
  return a clear capability error unless a host adapter is supplied.
- **Device A cloud model adapter needs explicit opt-in.** `HostCloudModel`
  requires `JARVIS_CORTEX_AGENT_CONFIRM=1`; without a configured provider it
  returns a capability error. It was not exercised against a live provider in
  this pass. Structured replies are parsed from the provider text; a malformed
  reply is reported as an error, not retried with a repair prompt.
- **Local inference on Device B** (Project X R1 / llama.cpp) is not wired into
  the Cortex agent host. Only the interface and resource gate exist.
- **Embeddings** use the existing retriever when configured; the Cortex host
  adapter's `embedding.generate` operation has no production provider in this
  build.
- **MCP tools inside agents/workflows** go through the host callback. On
  Device A the local agent host registers only `memory.search`, `graph.search`,
  `memory.propose` and `device.health`; MCP tool exposure to agents is not
  enabled, and external tools are never auto-approved.
- **Circular inference delegation** is prevented by delegation depth limits and
  by the gateway's remote-then-local direction. There is no separate runtime
  token for cross-device inference loops beyond those limits.

## Proactive and workflows

- **Notifications are not delivered.** The gateway background tick calls
  `workflow.tick` and `proactive.configure {tick:true}` but ignores the
  returned notifications. Telegram and Android notification delivery for
  proactive suggestions and workflow notify steps is not wired into the
  gateway.
- **Quiet hours use UTC.** Workflow `at_hour_utc` and proactive quiet hours are
  UTC; a local-time-zone schedule is not implemented.
- **Scheduler is a fixed slow tick**, not event-driven per mutation. Event
  triggers exist inside the workflow engine but the gateway does not dispatch
  them immediately on each memory change.
- **Workflow builder is a JSON editor.** The dashboard provides validation,
  dry-run, save, run and history. It is not a drag-and-drop node canvas.

## Dashboard

- **Browser interaction tests did not run.** Chromium was downloaded, but the
  host lacks system libraries (`libglib-2.0.so.0`). `npx tsc --noEmit` and
  `npm run build` pass. No screen was viewed in a browser in this pass.
- **Contradiction management and memory correction screens** are not separate
  pages. Graph/status views show evidence and counts; correction and deletion
  remain actions on the primary/chat/storage paths and are reflected in the
  graph after sync.
- **Provider/token usage, distributed task queue and resource monitoring
  panels** are not Cortex-specific dashboard pages; existing Telemetry and
  Control pages cover the gateway side.
- **Workflow editor** saves definitions as JSON text; there is no per-node form
  or visual connection editor.

## Android and hardware

- **No Android build was produced in this VM.** `ANDROID_NDK_HOME` is unset and
  NDK compiler binaries are missing; cross-compile fails at `cc-rs` with
  `failed to find tool "aarch64-linux-android-clang"` (and the armv7
  equivalent). Reproducible CI packaging for `cortexd` is not added.
- **No `xcore start --mode cortex` and no configuration wizard** for Device B.
  Device B runs `cortexd extension` manually or through the Magisk boot script.
- **Installer cleanup differs from the request.** `scripts/cortex-android-install.sh
  uninstall` deletes the Cortex prefix including databases; preserving user
  data by default is not implemented. Use the manual stop/remove command in
  `DEPLOYMENT_GUIDE.md` to keep data.
- **No watchdog for `cortexd`.** The existing watchdog script was not extended.
- **Termux fallback** is not verified. The installer targets rooted
  `/data/adb` (or `/data/local`).
- **No physical Galaxy A10 validation.** Boot survival, SELinux, mTLS on the
  phone, battery drain, thermal behavior, 24-hour soak and phone benchmarks
  were not measured and are not claimed.

## Benchmarks

- All numbers are Linux x86_64 release-host numbers with synthetic data. They
  do not represent phone performance.
- The synthetic generator reuses 500 entities and 50 keys, so only 500 live
  facts exist in the graph at every size; the larger sizes test history-edge
  volume, canonical inserts and sync cost.
- `context_packet_items` is 0 because the synthetic query text did not match
  the generator's values; packet build latency is measured, content quality is
  not.
- The "semantic path" timing uses `FakeEmbedder`; it does not measure a real
  embedding model.
- Agent execution overhead, workflow overhead, model inference latency, network
  delay simulation and network disconnect timing are not benchmarked as
  separate numbers. Disconnect/reconnect is covered functionally by the
  two-process test.
- Idle and peak RSS are process snapshots (`VmRSS`), not continuous peak
  tracking.
- 100,000-record run status is recorded in [BENCHMARK_RESULTS.md](BENCHMARK_RESULTS.md).

## Known correctness limits inherited from the first pass

- `graph.db` still has no schema version table; upgrades rely on additive
  `create ... if not exists`.
- Deterministic extraction covers a small set of first-person patterns; complex
  statements are skipped unless an approved model step is used.
- Superseded decision rows are not replayed as history during rebuild.
- The agent orchestrator is sequential; parallel subtasks are not enabled.

## Verification tools

- `cargo deny` and `cargo audit` results depend on tool installation; see
  [TEST_RESULTS.md](TEST_RESULTS.md) for what actually ran.
- Full `scripts/check.sh` was not run end to end if a required tool was absent;
  each available step is reported individually in `TEST_RESULTS.md`.
