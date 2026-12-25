# Remaining limitations

Current as of the final software verification and Android release pass on 2026-12-23.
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
  `JARVIS_CORTEX_AGENT_MODE=model` plus `JARVIS_CORTEX_AGENT_CONFIRM=1`.
- **Real R1 does not follow the strict agent tool-JSON protocol.** In the
  two-process run with the real R1 model, all eight agents ran `mode:"model"`
  on Device B over peer mTLS, but R1 answered with `{"tool":…}` instead of
  `{"action":…}`/`{"final":…}`. The runtime returned that text as final
  output with `tools_called: []` and no fallback marker. A stricter parser that
  treats unknown keys as an error and triggers deterministic fallback is a
  recommended follow-up; no runtime semantics were changed under the freeze.
- **Live-model evaluation score is low (4/20).** The real R1 model failed
  ambiguity, conflict, multi-hop, planning-JSON, tool-argument, hallucination
  and citation scenarios; raw outputs are in the `cortex-eval --live` report.
  Deterministic coverage is not a substitute for model intelligence.
- **Held-out deterministic gaps remain (6/48 failed).** Four unseen paraphrases
  are not recognized by `detect_intent`, and two temporal-correction phrasings
  are not extracted by `extract_from_text`. Reported honestly in
  `INTELLIGENCE_EVALUATION.md`; not tuned under the freeze.
- **Device B needs explicit model configuration.** `cortexd` reads
  `CORTEX_MODEL_ENDPOINT`/`CORTEX_MODEL_NAME` and
  `CORTEX_EMBED_ENDPOINT`/`CORTEX_EMBED_MODEL` for local compatible endpoints,
  or `CORTEX_INFERENCE_PEER` for owner-approved peer inference through Device
  A. Without them, model/embedding operations fail honestly. Real R1 inference
  and embedding over mTLS were exercised on host with two processes; two
  physical devices and phone latency remain unverified.
- **Peer inference/embedding is off by default.** The owner must enable it
  through `/v1/cortex/peer`; daily token quotas, per-call cancellation and
  vault/secret refusal apply, and requests are never forwarded onward to
  Cortex. Covering evidence now includes a real host two-process run
  (`r1_live`) with real R1 inference and embedding over mTLS; two physical
  phones were not available.
- **Local llama.cpp/Whisper engines on Device B** are not started or managed
  by `cortexd`; the host expects an already-running compatible endpoint.
- **Web research needs configuration.** On Device A, `research`/`web.search`
  require `JARVIS_WEB_SEARCH_URL` (https JSON endpoint, or loopback http for
  local use). Device B accepts only a loopback http search proxy and `web.read`
  is not available there; chat research falls back to Device A when Device B
  errors. Device A `web.read` refuses private/local hosts, credentials and
  non-text content and marks fetched text untrusted; redirects are not
  re-validated against private IPs after the initial DNS check. Tool ownership
  and the production research path are in [TOOL_EXECUTION.md](TOOL_EXECUTION.md).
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

- **Browser tests now pass on this host** after extracting Ubuntu libraries
  and fonts into `/tmp/chromium-libs` (no root): `direct.spec.ts` passed and a
  desktop Overview screenshot was inspected. The mobile layout was not
  screenshot-inspected.
- **No visual workflow canvas**, separate contradiction management screen, or
  per-node workflow form.
- **No provider/token/resource monitoring panels** specific to Cortex; existing
  Telemetry/Control pages cover the gateway side.

## Android and hardware

- **Android archives were built locally for both ABIs** (Primary and Cortex)
  with NDK r26d and verified with `readelf` and `ci/release.sh`. They were not
  installed or executed on a phone, and the GitHub Actions workflow was not
  executed here. Do not treat host-built archives as device-verified.
- **`cortexd` and engine binaries are not executed on Android here.** Only
  cross-compilation, architecture, dynamic dependencies, packaging and checksums
  were verified.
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
- Idle/peak RSS are `/proc/self/status` snapshots (`VmRSS`, `VmHWM`), not
  continuous sampling. The local model server is a separate process and its
  RSS is not part of the Cortex client number.
- 1k–100k host numbers and memory profiles are in
  [BENCHMARK_RESULTS.md](BENCHMARK_RESULTS.md); they do not represent phone
  performance.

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
- `scripts/check.sh` was run end to end with cargo/NDK env and passed
  (`ALL CHECKS PASSED`, exit 0). The ignored `stage14_router` test fails against
  R1 because it expects a specific Stage 14 adapter response; it remains
  environment/model specific. See `TEST_RESULTS.md`.

## Cloud-first pass notes (2026-12-24)

The statements above that say deterministic agents are the default and that
model mode needs `JARVIS_CORTEX_AGENT_MODE=model` are superseded for agents on
Device B: cloud-first model attempts through Device A are now the default (with
deterministic fallback), and local Device B chat endpoints require
`CORTEX_LOCAL_AGENT=1`. On Device A, cloud agents are attempted by default and
deterministic fallback runs on failure; `JARVIS_CORTEX_AGENT_CONFIRM=0` opts
out. The R1 `{"tool":…}` protocol gap is partly addressed: Device B and Device A
parsers now accept `{"tool":…,"arguments":…}` as an action alias, but real R1
with the cloud-first host has not been re-run in this pass. Other current
limits:

- **No live cloud provider execution in this pass.** No authorized provider
  credentials were available, so real Groq/Gemini/OpenRouter/Cerebras/OpenAI
  calls, live quota exhaustion and real provider switching were not run. Unit
  tests and the two-process E2E use loopback fixture servers and are reported
  separately from live results.
- **Streaming is not consumed by the gateway.** Providers support SSE and the
  capability view reports `provider_streaming: true`, but requests are bounded
  non-streaming (`streaming: false`) so redaction/budget/JSON validation finish
  before delivery. `Jarvis` SSE event endpoints already exist for final
  responses only.
- **Provider health is one persisted record.** It tracks the last selected
  provider state/quota cooldown globally, not per-provider history. Rotation
  and per-target budgets/limits still work.
- **Rate-limit `Retry-After` is not parsed.** Any HTTP 429 records a quota
  state with a fixed 300 s cooldown and rotates to the next fallback; budget
  exhaustion rotates without a long block.
- **`free_only` depends on owner configuration.** Since no API key proves a free
  account, a provider marked `unknown` is skipped in `free_only`; the owner must
  verify entitlement and mark `cost: free`. A misconfigured `free` label cannot
  be detected by code.
- **Tool definitions are bounded by job type.** Agent HTTP requests include the
  five generic cloud tools; per-agent permission checks still run in the agent
  runtime. Full OpenAI native tool-call negotiation is not used on the general
  chat path.
- **No new Android device verification.** Archives were rebuilt and validated
  on the host only; physical Galaxy A10 boot/install and phone memory without
  `llama-server` remain unverified. `cortex-bench` memory numbers without
  `llama-server` are host numbers.

## V1 final pass notes (2026-12-24)

- **Real incremental streaming is now implemented** for conversational chat on
  providers that support SSE: gateway `POST /v1/chat/stream`, dashboard
  `/api/chat/stream`, Chat incremental rendering and Cancel. Non-streaming
  providers use a same-request JSON fallback. Agents/tool jobs stay complete
  and validated before execution. The earlier note that streaming is not
  consumed is superseded.
- **Cloud credentials are sealed in the provider manager** and legacy env
  profiles remain supported. Keys are never printed by `verify-cloud` or the
  device routes.
- **Monthly spending limits are not implemented.** Daily token, daily cost and
  per-call cost limits are optional (`0` = unlimited); usage accounting still
  runs. Monthly limits need a schema migration and budget-table extension.
- **Android archives not rebuilt in the 2026-12-24 VM pass.** `dist/` was
  absent; the Android NDK r26d, Rust Android targets, and native `whisper.cpp`,
  `espeak-ng` and `llama.cpp` outputs were not present. They were restored and
  all six archives rebuilt in the 2026-12-25 deployment fix pass (section
  below).
- **Live provider verification not run.** No owner credentials were available,
  so `verify-cloud --authorize` live conversation/JSON/tool/streaming/embedding
  checks and real 429 handling were not executed. Host tests use fixture
  servers and are labeled host-tested.
- **No physical Galaxy A10 verification.** Two-device pairing, boot service,
  telemetry accuracy, streaming latency, offline queue recovery and memory
  benchmarks on physical devices remain owner/hardware checks.
- **Some device actions are not exposed over the network.** Restart service,
  change resource profile and remove trusted device return honest unsupported
  responses and disabled UI buttons; they stay on-device operations.
- **Setup wizard owner PIN is setup metadata.** It is stored as a SHA-256 hash
  in the private wizard profile and is not wired into the existing Supabase
  dashboard auth or vault PIN controls.
- **Dashboard reuses existing screens.** Visual workflow editing, separate
  entity-explorer/timeline/contradiction routes and a few brief sub-screens
  remain inside existing components or are follow-up UI work; existing
  functionality is preserved rather than duplicated.
- **Playwright browser tests** require Chromium at `/usr/bin/chromium` and a
  Supabase fixture (`.env.fixture`); they were not run in this VM.
- **Cargo deny/audit binaries** are not installed in this VM, so those two
  checks could not run in this pass. `cargo fmt`, `cargo clippy -- -D warnings`,
  the full workspace tests and the host CI shell tests passed as recorded in
  [FINAL_RELEASE_REPORT.md](FINAL_RELEASE_REPORT.md).

## Android deployment fix pass (2026-12-25)

- **Android archives rebuilt.** All six archives were rebuilt from the fix
  branch with NDK r26d and verified by `ci/release.sh`. They were still not
  installed on a physical Galaxy A10; boot survival, SELinux, mTLS on the
  phone and vendor toybox behavior remain hardware checks.
- **Installer and wizard fixes.** The setup wizard and Cortex installer are
  POSIX `sh` (works with Android `mksh`), the wizard is retained after install
  for both roles, the Primary packaged wizard configures the installed gateway
  through the `jarvis` CLI without a source checkout, the installer prints
  permanent wizard paths, and required Android tools (including `zstd`) are
  checked with clear errors. Actual installation lifecycle tests run in
  isolated temporary roots; see [FINAL_RELEASE_REPORT.md](FINAL_RELEASE_REPORT.md).
- **Device B web search is loopback-only by design.** `web.read` remains
  unavailable on Device B; the research production path and tool ownership are
  in [TOOL_EXECUTION.md](TOOL_EXECUTION.md). Live third-party search and phone
  networking were not exercised here.
