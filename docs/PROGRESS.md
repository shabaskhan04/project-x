## Release Candidate 1 · 2026-12-25

PR #11 (`Fix Android deployment wizard, installer and Cortex environment
propagation`) merged to `main` as `fa8f98c51fe256cfed5ad1c0f18061518a7b0727`.
RC1 publication pass on a release branch: rewrote `README.md` for the
cloud-first architecture; added `docs/INSTALLATION.md`,
`docs/TESTING_GUIDE.md` (37 realistic assistant tests),
`docs/RELEASE_NOTES_v1.0.0-rc.1.md` and `tools/package-release.sh`; updated
the release report with the merged main commit. Rebuilt the Linux x86_64
package, six Android archives and the complete
`project-x-v1.0.0-rc.1.tar.gz` distribution from the tagged commit; verified
checksums; published the `v1.0.0-rc.1` GitHub prerelease with all assets and
verified the download links. Physical Galaxy A10 and live provider tests were
not run.

## Android deployment fix pass · 2026-12-25

Branch `fix/android-deployment-defects` from merged `main` commit
`65ddec5` (PR open, not merged). Source review defects fixed: POSIX `sh` setup
wizard and Cortex installer; permanent setup-wizard retention for both roles;
Primary packaged wizard configures the installed gateway through the `jarvis`
CLI without `xcore.sh`; unified installer prints permanent wizard paths and
checks required Android tools including `zstd`; actual install/configure/upgrade/
rollback/restart/uninstall tests in isolated temp roots (`ci/unified-install-test.sh`);
negative tests for invalid role overrides and unauthorized provider fallback;
research web-search host verification and `docs/cortex/TOOL_EXECUTION.md`.
All six Android archives rebuilt and verified with `ci/release.sh`; host checks
rerun on this branch. Follow-up on the same branch: the generated Cortex boot
script now allowlists, validates and exports `CORTEX_*` values before
`exec cortexd` (no `eval`); the secondary wizard validates inputs and writes
every value single-quoted; `ci/unified-install-test.sh` covers the full
lifecycle for both roles and both ARM64 and ARMv7, asserts inherited Cortex
environment on first start and restart, and rejects a tampered environment
file. `scripts/check.sh` passed (`ALL CHECKS PASSED`, 240 tests passed, 4
ignored) and all six archives were rebuilt and verified. Physical A10
validation remains hardware-dependent.

## V1 release engineering pass · 2026-12-24

Restored the local build environment and completed release engineering only:
no new features and no external push or publish. Built the six Android archives
(Primary, Cortex and optional local inference for ARM64 and ARMv7) from
`4158761`, verified them with `ci/release.sh`, and proved `tools/unified-install.sh`
against the final archives with the new `ci/unified-install-test.sh`. Host
checks passed: `cargo fmt --all -- --check`, `cargo clippy --workspace
--all-targets -- -D warnings`, `cargo test --workspace --no-fail-fast` (235
passed, 0 failed, 4 ignored), `cargo deny check`, `cargo audit`, and
`scripts/check.sh` (`ALL CHECKS PASSED`). Dashboard `npm ci` and `npm run build`
passed. Playwright `direct.spec.ts` passed on desktop and Pixel 5 mobile
viewports with extracted Chromium libraries and a temporary fontconfig;
`dashboard.spec.ts` was not run (needs local Supabase/Docker fixture).

Changes: BYOK tests added in `providers.rs`, `cloud/runtime.rs` and
`cortex/host.rs`; fixed `set_routing`/`load_routing` rejecting documented
`provider:model` and `local:model` role overrides; fixed the mobile dashboard
layout (stacked column on narrow screens); added `docs/cortex/PAIRING.md` and
`ci/unified-install-test.sh`; rewrote `docs/cortex/FINAL_RELEASE_REPORT.md`.
Built `dist/project-x-v1-release.tar.gz` with the six archives, installer,
wizard, docs, provider examples, `SHA256SUMS`, report and a source Git bundle.
Not verified: live providers, physical Galaxy A10 devices, `dashboard.spec.ts`,
and remote CI. See `docs/cortex/FINAL_RELEASE_REPORT.md`.

## Project X Cortex production readiness pass · 2026-12-22

Completed Phases 0–10 locally on the feature branch (checkpoint commits;
nothing pushed or deployed). Host-verified; device/CI validation still open.

- **Phase 1 gateway blocking:** detached per-request sessions for file-backed
  HTTP/Telegram/voice/loop paths (own SQLite connections, shared provider
  runtime); atomic conditional task transitions; cooperative cancel for
  running tasks; `task_exec` markers cleared on start. New
  `crates/jarvis-gateway/tests/concurrency.rs`: 7 passed.
- **Phase 2 agents:** `crates/jarvis-gateway/src/agents_local.rs` gives all
  eight built-in agents deterministic evidence-backed pipelines on Device A,
  scoped extra tools, and remote-then-local chat fallback. `crates/jarvis-cortex/src/host.rs`
  is the production `cortexd` host with real scoped tools and local/peer model
  adapters.
- **Phase 3 routing:** `crates/jarvis-gateway/src/peer.rs` owner-gated peer
  inference/embedding with daily quota, cancellation and vault refusal;
  protocol ops `inference.request`, `inference.cancel`, `embedding.request`;
  routes `GET/POST /v1/cortex/peer`; `free_only` routing mode.
- **Phase 4 sync:** adaptive bounded batches and yields; `sync_all` cap 20,000
  batches. 100,000-record release host run now `complete:true` (110.17 s sync,
  500 entities / 100,000 relationships).
- **Phase 5 notifications:** `notify.rs` durable inbox (`notifications` table)
  with dedupe, vault refusal, Telegram outbox queue for a paired owner;
  routes `GET /v1/notifications`, `POST /v1/notifications/ack`; tick ingests
  proactive suggestions and workflow `notify` output.
- **Phase 6 dashboard:** notification inbox with acknowledge on the Proactive
  screen; `/v1/cortex/peer` and notification routes allowlisted; OpenAPI
  regenerated; `npx tsc --noEmit` passes; browser interaction not run.
- **Phase 7–8:** CI workflows define Android NDK builds/artifacts and
  `scripts/cortex-android-install.sh` passes syntax check (no local NDK build).
  `cargo deny check` passed; ignored tests documented (3 environment-gated).
- **Phase 9 evaluation:** `cortex-eval` ran 200 deterministic scenarios — 200
  passed, 0 failed (routing 40, agents 40, memory 40, safety 40,
  notifications 40). Host-only; no live model/network.
- **Phase 10 docs:** added `RELEASE_READINESS.md`,
  `INTELLIGENCE_EVALUATION.md`, `A10_FIRST_BOOT.md`; updated
  `IMPLEMENTATION_STATE.md`, `FINAL_REPORT.md`, `DEPLOYMENT_GUIDE.md`,
  `BENCHMARK_RESULTS.md`, `REMAINING_LIMITATIONS.md`, `TEST_RESULTS.md`,
  `INTEGRATION_REPORT.md`, `docs/device-checklist.md` and this file.

Host checks: `cargo test --workspace --no-fail-fast` 229 passed / 0 failed /
3 ignored; `cargo fmt --all -- --check` passed; `cargo clippy --workspace
--all-targets -- -D warnings` passed; `cargo deny check` passed; `cargo audit`
exit 0 (no vulnerabilities, 9 allowed transitive warnings); `npx tsc --noEmit`
passed. Not verified: physical Galaxy A10, local Android build (NDK missing in
VM), Playwright/dashboard in a browser, live model/provider/Telegram/web-search,
full `scripts/check.sh`.

## Project X Cortex second implementation pass · 2026-12-22

Connected the Cortex components to the gateway, assistant pipeline and
dashboard. All changes are uncommitted on the current feature branch.

- **Gateway bridge** (`crates/jarvis-gateway/src/cortex.rs`): mTLS peer client
  over the existing cluster transport with circuit breaker, bounded deadline,
  cached capabilities, `/v1/status` diagnostics, background `cortex-sync`
  thread, and a slow tick calling `workflow.tick` and `proactive.configure`.
- **Shared chat pipeline**: `answer_turn` now calls Cortex only for eligible
  turns and deterministic intents (decisions, projects, commitments,
  connections, schedule, research, review, weekly summary). Commands, blocked
  turns, vault checks and memory hits stay local. Graph answers are single-line
  and bounded so primary task/turn rows accept them; source ids and confirmation
  state are shown; missing evidence is stated honestly. Device B off falls back
  to the existing local/cloud path.
- **Protocol and sync**: `CORTEX_OPS` extended to 17 operations including
  `proactive.status/configure`, `workflow.tick/save/runs`; `workflow.execute`
  dry-run; `graph.sync` record batches; workflow list runs. Gateway
  `/v1/cortex/*` routes added with scopes, OpenAPI regenerated; dashboard
  `/api/direct` allowlists updated.
- **Agent host on Device A**: local `HostCloudModel` using the existing cloud
  answer path (owner opt-in `JARVIS_CORTEX_AGENT_CONFIRM=1`, capability errors),
  plus bound `memory.search`, `graph.search`, `memory.propose`, `device.health`
  tools and remote-then-local agent fallback. No auto-approved external writes.
- **Dashboard**: new `dashboard/app/cortex.tsx` with five live pages: Cortex
  overview, interactive SVG knowledge graph explorer (zoom, pan, search,
  filters, expand, evidence), agents with run timeline and cancel, workflows
  (validated JSON editor with save, dry-run, run, history, approve/reject) and
  proactive settings. No sample data. The workflow builder is JSON-based, not a
  drag-and-drop canvas.
- **Graph**: `works_on`, `member_of`, `involved_in` are multi-valued; an
  inferred extra value records an `unconfirmed_conflict` while the confirmed
  fact stays live. Fixed a regression in the existing graph test.
- **Two-process E2E** (`crates/jarvis-gateway/tests/cortex_e2e.rs`): real
  gateway process and separate Cortex process, separate databases and mTLS
  identities; checks pairing, vault canary isolation, graph answers through
  chat, honest agent failure, local fallback with Device B stopped, reconnect
  and sync.
- **Benchmarks**: release `cortex-bench` run at 1k/5k/10k/50k records and a
  100k run. The 100k sync stopped at the `sync_all` 200-batch cap
  (`complete:false`); numbers are host-only and in
  `docs/cortex/BENCHMARK_RESULTS.md`.
- **Docs**: added `INTEGRATION_REPORT.md`, `DEPLOYMENT_GUIDE.md`,
  `BENCHMARK_RESULTS.md`, `REMAINING_LIMITATIONS.md`; updated
  `IMPLEMENTATION_STATE.md`, `FINAL_REPORT.md`, `TEST_RESULTS.md`,
  `ARCHITECTURE.md`, `DECISIONS.md`, `docs/device-checklist.md`.

Verified on host: `cargo test --workspace --no-fail-fast` (213 passed, 0
failed, 3 ignored), `cargo test -p jarvis-gateway --test cortex_e2e` (2
passed), `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets
-- -D warnings`, `cargo deny check licenses`, `cargo deny check advisories`,
dashboard `npx tsc --noEmit` and `npm run build`. Not verified: Android
cross-compile (NDK and `aarch64-linux-android-clang` missing), physical Galaxy
A10, Playwright browser tests (Chromium system library `libglib-2.0.so.0`
missing), live cloud provider call, real local model/embedding on Device B,
proactive/workflow notification delivery, and `cargo audit` (tool build not
finished when recorded). The gateway global mutex is still held across remote
Cortex calls. Deferred device checks appended to `docs/device-checklist.md`.

## Instant local commands in rules · 2026-12-18

Added deterministic instant commands that run before any model call:

- `crates/jarvis-android/src/instant.rs`: parses and runs time, volume
  (percent, up, down), brightness (percent, raw 0–255, up, down), torch,
  media (play, pause, next, previous), timer and open app. Each device command
  builds a closed root shell line (`su -c`) from fixed words and validated
  numbers only. No user text reaches the shell. Open app resolves only
  installed packages from `cmd package list packages` and then runs `monkey`;
  unknown or ambiguous names reply “I don't have that app.”
- `crates/jarvis-core/src/lib.rs`: `Proc::root` runs one allowlisted root line
  on Android with a 2 second deadline and 32 KiB output limit. It accepts only
  commands starting with `cmd`, `settings`, `am`, `input`, `monkey` or `date`
  and rejects any shell characters.
- `crates/jarvis-brain`: `time` (and “what time is it”) returns the local time
  from the clock and time zone. `rules::rule` maps the instant commands to
  brain commands, so the brain executes them as `Command` turns before the
  router or chat model. MCP `ask` turns cannot run device commands.
- `jarvis-android::Control::request` now accepts only `device ...` lines.
  Natural phrases (“turn on the flashlight”, “set volume to 40%”, “open
  settings”) go through the brain instant rules and need no confirmation.
  `jarvis device ...` actions keep their 30 second confirmation and undo.
- Existing `timer 2 minutes` still creates a reminder; `set timer ...` and
  `start timer ...` open the Android timer.
- Tests: `jarvis-android` instant parse/reply/root-line tests and updated
  device request test; `jarvis-brain` rule tests with a fake phone root
  process proving no model call, MCP block and malicious text never reaches
  the shell; `jarvis-gateway` test that `time` returns a command turn with no
  queued job. Updated `docs/stage-10.md`.

Verification on host: `cargo test -p jarvis-android -p jarvis-brain` passed
(6 and 17 tests plus doc test) and the gateway time test passed. No real
phone, root shell or physical volume, brightness, torch, media, timer or app
launch was checked. Device checks are deferred to `docs/device-checklist.md`.

## Live setup checks and readable chat commands · 2026-12-18

`xcore.sh setup` now verifies the remaining required services with safe live
checks instead of trusting saved settings or file checks alone:

- **Telegram:** calls the Telegram `getMe` endpoint with the saved bot token
  (token passed to curl on stdin). Reports Telegram set up only when Telegram
  returns `ok: true`; otherwise lists `telegram` missing.
- **Dashboard:** after writing `dashboard/.env.local` and the dashboard token,
  calls Supabase `auth/v1/settings` with the anon key and calls the local
gateway `/v1/status` with the dashboard token. Reports the dashboard set up
  only when both checks pass.
- **Supabase backup and sync and encrypted relay:** calls Supabase
  `rest/v1/rpc/backup_owner` with the user access token and checks for an owner
  UUID. Reports backup and sync set up only when this passes. Reports encrypted
  relay set up only when the mail key is saved and this check passes.
- **LAN HTTP:** checks the saved IPv4 address is on a local interface (`ip -4`
  or `hostname -I`) and that the gateway answers on
  `http://ADDR:PORT/v1/status`. Reports LAN HTTP set up only when both pass.
- **Voice:** checks the Whisper model file is readable and non-empty, runs
  `whisper-cli --help`, `ffmpeg -version` and `espeak-ng --version`, checks any
  saved button input device exists, and calls the new `jarvis voice status` CLI
  route (`GET /v1/voice/status`). Reports voice set up only when the gateway
  reports the voice button configured.
- **Chat output:** `xcore` interactive `/status`, `/tasks`, `/reminders`,
  `/nodes`, `/jobs` and `/doctor` now print plain text through a JSON formatter
  instead of raw JSON. `xcore chat` prints the reply text, not the JSON wrapper.
  Top-level `xcore status`, `doctor`, `tasks`, `reminders`, `nodes`, `jobs`,
  `google accounts` and `voice status` also print plain text.
- **Brain slash commands:** `jarvis-brain` rules now accept `/status`, `/help`,
  `/start`, `/tasks`, `/reminders`, `/schedules`, `/nodes`, `/jobs`, `/cloud
  on|off`, `/remind ...`, `/schedule ...` and `/emergency ...` so dashboard chat
  and other API chat channels return the same readable text.
- **Tests:** `ci/xcore-setup-test.sh` stubs `ip`, `curl` and `jarvis` to cover
  positive live verification, failed Telegram/Supabase/backup/LAN/voice checks,
  existing Google/MCP/node/cloud negative checks, invalid `mcp.json`, empty
  offline setup, interactive chat command formatting and `xcore chat` reply
  formatting. Added a brain unit test for slash commands.
- **Docs updated:** `README.md`, `SETUP.md`, `docs/STANDALONE.md`,
  `docs/LINUX_OWNER_TESTING.md`, `docs/OWNER_PRETEST_LINUX.md`,
  `docs/IMPLEMENTATION_MATRIX.md`, `101/02-usage.md`, `101/honesty.md` and this
  log.

Verification on host: `bash -n xcore.sh` and `bash -n ci/xcore-setup-test.sh`
passed; `bash ci/xcore-setup-test.sh` passed all seven scenarios; `bash
ci/setup-all-test.sh` passed. Could not run `cargo test` or build the real
gateway here because cargo is not installed in this container. Live Telegram,
Supabase, LAN, voice-tool and dashboard checks were verified only against the
stubbed endpoints, not real external services.

## Enforced setup and required service steps · 2026-12-18

`xcore.sh setup` now enforces the required service list and turns services on
where the script can:

- Prompts and saves cloud (Groq), Telegram, Supabase/dashboard, Supabase user
  access token, device UUID, recovery passphrase and relay mail key in the
  private `env.sh` (mode 600). Missing backup values are generated.
- Adds embedding setup: an embedding GGUF path or loopback URL prompt, starts
  `llama-server --embedding` on a saved port (using `LLAMA_SERVER`,
  `$REPO/llama-server` or PATH), saves the embedder PID/log, sets the endpoint
  with `jarvis embedding set`, activates the index (restarts the gateway when
  needed) and runs an index step. Setup verifies the local `/health` endpoint
  before reporting embeddings as on. `stop` stops the embedder.
- Adds voice setup: Whisper model path, checks `whisper-cli`, `ffmpeg` and
  `espeak-ng`, sets voice reply on and writes optional button input variables.
- Adds MCP setup: copies an owner `mcp.json` into the data directory with mode
  600 and checks that at least one enabled server has an approved tool and a
  usable transport (`https://` URL with `https://` probe, or absolute executable
  command). After start it runs `jarvis mcp list` for each usable server and
  reports MCP tools as on only when every usable server answers with a tool list
  and no error.
- Adds Google OAuth client ID/secret prompts, a private LAN IPv4 prompt
  (validated, cleartext warning), and a laptop tool check (`python3`, `git`,
  `npm`).
- Runs `jarvis google accounts` after start. Setup reports Google accounts as
  connected only when an account is active (not revoked), has an email and has
  refresh access (`has_refresh: true`); otherwise it reports Google OAuth as
  missing.
- Resumes the morning brief after the gateway starts, switches cloud on with
  `jarvis cloud on` and reports cloud as missing if the switch fails, checks
  Google accounts and MCP server answers, checks `jarvis nodes` for the second
  A10, and builds/starts the dashboard local preview by default (new `[Y/n]`).
- Second A10 status comes from `jarvis nodes`. Setup reports it paired (with
  names) only when at least one node is listed, and notes that chat work is not
  routed to it yet. With no node listed, setup lists it as missing.
- Ends with a required service status list. Missing items are named and setup
  still allows offline use: it prints that rules, memory, reminders and the
  queue work offline and asks the user to press Enter to continue offline (or
  Ctrl+C to stop). Non-interactive runs do not block.
- Adds `ci/xcore-setup-test.sh` with stubbed `jarvis`, `llama-server` and
  `curl` binaries. It covers positive setup, revoked Google account, failing
  MCP server, invalid `mcp.json`, cloud switch failure, missing node and empty
  offline setup.
- Docs updated: `README.md`, `SETUP.md`, `docs/STANDALONE.md`,
  `docs/QUICK_START.md`, `docs/providers.md`, `docs/OPERATIONS.md`,
  `docs/LINUX_OWNER_TESTING.md`, `docs/OWNER_PRETEST_LINUX.md`,
  `docs/IMPLEMENTATION_MATRIX.md`, `docs/QUESTIONS.md`, `101/02-usage.md`,
  `101/honesty.md` and this log.

Verification on host: `bash -n xcore.sh` passed; `bash ci/xcore-setup-test.sh`
passed. Positive run: Google connected, MCP on (1 server answered), second A10
paired with node name, cloud on, and the summary said all required services are
set up. Negative run with revoked Google, MCP error, no node and cloud switch
failure listed exactly `cloud google oauth mcp tools second A10 compute node`
as missing and did not print `Google accounts: connected.` or `MCP tools: on`.
Invalid `mcp.json` listed only `mcp tools` missing. Empty offline setup exited
0, answered `calculate 24 * 7` with `168`, listed all missing required services
and did not block. `bash ci/setup-all-test.sh` also passed. Could not build the
real gateway here because cargo is not installed in this container, and no live
embedding model, cloud, Supabase, Google or Vercel service was run.

## Setup requirement classification and docs update · 2026-12-18

Owner-confirmed classification applied to the user-facing docs and the 101
guide:

- **Required in the full setup:** cloud provider (setup required; offline rules,
  memory, reminders and queue still work without network), embeddings,
  dashboard, Telegram, voice, MCP tools and morning brief, Google accounts and
  OAuth, Supabase backup and sync, encrypted relay, LAN HTTP access (encrypted
  network only), laptop tools (ingestion, training, `web/` viewer) and the
  second A10 compute node.
- **Optional:** local chat model (R1/Qwen) is not needed; the Linux coding
  worker is optional and can be set up later.
- Updated `README.md`, `SETUP.md`, `docs/STANDALONE.md`, `docs/QUICK_START.md`,
  `docs/VERCEL_DASHBOARD.md`, `docs/providers.md`, `docs/A10_DEPLOYMENT.md`,
  `docs/how-it-works.md`, `docs/OPERATIONS.md`, `docs/LINUX_OWNER_TESTING.md`,
  `docs/OWNER_TEST.md`, `docs/OWNER_PRETEST_LINUX.md`,
  `docs/LINUX_TO_A10_MIGRATION.md`, `docs/IMPLEMENTATION_MATRIX.md`,
  `docs/MASTER_CHECKLIST.md`, `docs/QUESTIONS.md`, `tools/worker/README.md`,
  the whole `101/` guide and setup prompt wording.
- No runtime default changed: cloud is still off until configured and switched
  on, voice stays off until configured, and the morning brief still starts
  paused. Docs now mark them required and tell the owner to enable them during
  setup. The second A10 is marked required but still not wired into chat; that
  limitation remains explicit. Live cloud, Supabase/Vercel and A10 checks stay
  open.

Verified on host: docs review. Checks for the text-only script prompt edits:
`bash -n xcore.sh tools/standalone/setup.in scripts/setup-all.sh` and
`sh ci/setup-all-test.sh`.

## Shared turn pipeline, memory capture and offline cloud queue · 2026-12-17

- Storage migration 015 adds durable `turns` for every channel, cloud queue
  metadata on `jobs` (`source_channel`, `reply_to`, `expires_at`,
  `route_reason`, `cancel_requested`, `delivered_at`) and chunk provenance
  (`origin`, `source_turn`). Archive, migration and sync cover the new table.
- Brain and gateway share `answer_turn` for button, Telegram and API text.
  Safe user/assistant messages and auto-captured first-person statements are
  stored; explicit `remember` captures people, place, tags, time and source.
  Personal recall resolves recent people/places, asks for clarification when
  ambiguous, and keeps misses local. Structured `TurnClass` plus fixed answer
  templates keep facts and acknowledgements deterministic.
- Cloud queueing moved to the gateway: queue only when cloud is configured,
  policy is not `never` and the queue is enabled; normalized duplicate
  questions share one queued/running job; TTL expiry, cancellation and
  attempted-failure no-duplicate behavior are enforced. Cloud context is off
  by default; `JARVIS_CLOUD_CONTEXT=recent` sends at most the last 3 safe user
  turns and records `context_sent`. Commands, blocked requests and memory
  captures are excluded. Telegram/button results deliver once.
- Voice freeform speech routes through the shared turn pipeline; local
  confirmation covers sensitive commands; the heavy permit and governor are
  released before router, memory, cloud and TTS.
- New gateway routes and dashboard views: `/v1/turns`, `/v1/memory/chunks`,
  `/v1/queue`, `/v1/queue/{id}/cancel`, `/v1/voice/status`; dashboard has
  Conversations, Memory chunks, Queue (with cancel), Voice status and
  Workers/Nodes views, plus Chat route/source/job/direct badges. Direct proxy
  allows read-only new routes and queue cancel only for the owner.
- Setup and docs: standalone R1 registration uses `--required-mb 700`; fresh
  start with an enabled embedding backend auto-creates/activates its index;
  docs describe default phone path without local chat LLM, cloud context/queue
  defaults, optional embeddings/voice estimates, and dashboard visibility.
  The compute cluster is still not wired into chat offload.
- Tests added for examples A-D, pronoun/place ambiguity, cloud queue dedupe,
  retryable/failed/policy-never outcomes, canary-only routes, opt-in recent
  context, storage migration 14->15 and capture metadata. OpenAPI regenerated.
- Added `101/` with simple flow, usage, happy path, user flow, checklist,
  troubleshooting, glossary and a child-friendly `honesty.md`. Updated README,
  how-it-works, implementation matrix, master checklist, questions, metrics
  and dashboard evidence notes.

Verified on host: `cargo fmt --all -- --check`, `cargo clippy --workspace
--all-targets -- -D warnings`, `cargo test --workspace --no-fail-fast`,
`sh scripts/check.sh` (all checks passed, canary grep clean) and
`cd dashboard && npm run build` passed. Playwright `direct.spec.ts` could not
run because Chromium is not installed in this environment, so the new
dashboard views were not viewed in a browser. `ci/locomo.sh` passed as a
retrieval regression (single-hop 0.437, temporal 0.492, multi-hop 0.124,
open-domain 0.140 recall@6). Not verified: real A10 phone behavior, live cloud
provider, real Whisper/espeak/embedder memory, dashboard Vercel deployment.
Deferred checks are appended to `docs/device-checklist.md`.

# PROGRESS

## Standalone R1 release · v0.1.0

- Published [Linux and Android installers with SHA-256 checksums](https://github.com/shabaskhan04/project-x/releases/tag/v0.1.0). Both public downloads matched the local release checksums.
- Verified Linux setup, the Hugging Face download, local model registration, generation and restart. Checked both Android ELF architectures and embedded archives. Phone execution, boot persistence and live optional integrations remain open.
- The separate Android release-candidate workflow failed during CMake configuration on `2ee7d66`. The Termux artifacts were built locally. See the [installation guide](STANDALONE.md) and [device checklist](device-checklist.md).

## Dashboard dependency refresh · 2026-12-16

- `xcore.sh`: `dashboard_packages_ready` now checks for `node_modules`, the
  hidden npm lockfile, a newer `package-lock.json`, and `npm ls --depth=0`
  before starting the dashboard. A stale tree from an older lockfile is
  refreshed with `npm ci` instead of failing the Next.js build with missing
  packages (`lucide-react`, `recharts`, `class-variance-authority`).
- Verified on host: `npm ci` added the missing packages, `npm run build`
  compiled and type-checked, and `xcore dashboard` started the local preview on
  the next free port (3000 and 3001 were busy; port 3002 chosen and saved in
  `env.sh`).

## Interactive all-in-one laptop setup · 2026-12-16

- `scripts/setup-all.sh`: one interactive entry point for a Linux source
  checkout. Five steps: check and offer to install missing laptop tools, Rust
  targets and cargo tools with `scripts/setup-linux.sh` (which dispatches to
  `setup-arch.sh` on Arch/Omarchy); check or download the Android NDK with
  `scripts/setup-ndk.sh`; build `jarvis-gateway`; run `xcore.sh setup` for the
  optional Groq, Telegram and Supabase/dashboard prompts and start X; offer the
  automated checks. It asks before sudo or an NDK download, warns when free
  space is below 3 GiB, and supports `--yes`, `--run-checks`, `--no-checks` and
  `--help`. `XCORE_HOME` still selects the data directory.
- `ci/setup-all-test.sh`: stubbed host test for the help text, the happy path
  with tools and NDK present, the missing-tool setup path and the missing-NDK
  setup path. Added to `scripts/check.sh`.
- Updated `README.md`, `SETUP.md` and `docs/OWNER_PRETEST_LINUX.md` with the
  one-command setup entry point.

Verified on host: `bash -n`, `shellcheck` and `ci/setup-all-test.sh` pass. A
non-interactive run with temporary `HOME` and `XCORE_HOME` built the gateway,
started it on a free port (8765/8766 were busy), wrote mode-600 settings and
passed the offline `calculate 24 * 7` -> `168` self-test. Not verified: fresh
machine sudo package installation, an actual NDK download (NDK was already
present), interactive terminal prompts on a new host, or `--run-checks` from
this script.

## Device telemetry, quick start and two-A10 status · 2026-12-16

- `crates/jarvis-gateway/src/telemetry.rs`: new `GET /v1/telemetry` (scope
  `status`). It reports device battery percent/status/temperature, CPU/SoC
  temperature and thermal zones, CPU usage and load, memory and swap, storage
  free/total, uptime, and API use (cloud on/off, routing mode, provider health,
  today's token and cost budget used/remaining). Missing kernel files return
  null. `android_probes` and `service_reachability` stay local-socket only.
- `crates/jarvis-storage/src/cloud.rs`: added `cloud_budget()` to read today's
  reserved tokens and cost.
- `dashboard/app/telemetry.tsx`: added **Device telemetry** cards (battery,
  temperature, CPU, memory, storage, API usage, provider health, uptime) and
  added `/v1/telemetry` to the gateway endpoint list. `/api/direct` and
  `/api/telemetry` allow the new route.
- `docs/QUICK_START.md`: new simple guide for dashboard setup, daily use and
  the two-A10 status. Updated `README.md`, `docs/VERCEL_DASHBOARD.md`,
  `docs/A10_DEPLOYMENT.md`, `docs/stage-11.md`, `docs/stage-13.md`,
  `docs/MASTER_CHECKLIST.md` and `docs/device-checklist.md`.
- Two A10s: the `jarvisd cluster` pairing protocol is host-tested, but the
  gateway chat path is not wired to it and there is no Android boot service for
  cluster extension mode. The Python worker daemon is Linux-only. A second A10
  is not ready as a daily computing node.

Verified on host: gateway telemetry test passed; OpenAPI regenerated and
contract test passed; `npm run build` passed; `direct.spec.ts` passed. Not
verified: real A10 battery/temperature/CPU readings, live Vercel/Supabase/tunnel,
or two-A10 cluster pairing on real phones.

## Telemetry page · 2026-12-16

- `dashboard/app/telemetry.tsx`: new **Telemetry** page under System. It shows
  all 13 phone report groups (Health, Queues, Errors, Facts, Chunks, Reminders,
  Schedules, Progress, Transcripts, Nodes, Policies, MCP servers, Spend caps),
  stored heartbeats, backup snapshots, recent relay requests, and raw JSON for
  all 22 read-only gateway endpoints. It refreshes every 10 seconds and keeps
  empty states empty.
- `dashboard/app/api/telemetry/route.ts`: owner-only route that reads all
  allowlisted GET endpoints in batches of 6 with a 5 second timeout and one
  retry on 429, so the phone gateway stays inside its 16 request slots.
- `dashboard/app/dashboard.tsx`: added the Telemetry page to the System group
  and kept the heartbeat list for display.

Verified on host: `npm run build` passed; a temporary Playwright check against
 a real gateway confirmed 22 of 22 endpoints answered and all report groups
were visible; `npx playwright test direct.spec.ts` passed.

## shadcn dashboard hosted on Vercel · 2026-12-16

- `dashboard/`: rebuilt the UI with Tailwind CSS 4, shadcn/ui components
  (Radix, `class-variance-authority`, `clsx`, `tailwind-merge`, `lucide-react`)
  and Recharts. Dark control-room layout with an icon rail, grouped page
  sidebar with page search, status cards, task activity area chart, task
  completion gauge, recent tasks table, and restyled Chat, Tasks, Workers,
  Vault and control screens. All values still come from the real gateway; empty
  states stay empty. Playwright labels and routes are unchanged.
- Vercel hosting: `dashboard/.env.example`, `docs/VERCEL_DASHBOARD.md`, and
  `/api/direct` and `/api/tasks` now use `maxDuration = 30` with a 25 second
  gateway proxy timeout. The phone runs only the gateway API; the dashboard is
  hosted on Vercel and calls the phone through a Cloudflare Tunnel or Tailscale
  Funnel HTTPS URL. The CSP allows inline style attributes for charts while
  scripts stay nonce-only.
- `xcore.sh`: setup asks for an optional public HTTPS gateway URL for Vercel
  and writes it as `JARVIS_GATEWAY_URL` in `dashboard/.env.local`; local preview
  starts only when asked (`[y/N]`). Setup prints the Vercel variable names and
  guide path.
- Docs updated: `SETUP.md`, `README.md`, `docs/OWNER_PRETEST_LINUX.md`,
  `docs/stage-13.md`.

Verified on host: `cd dashboard && npm run build` passed; `npx playwright test
 direct.spec.ts` passed (1 passed) against a real temporary gateway and auth
fixture; Overview, Tasks and login screens were viewed in Chromium with
synthetic tasks. Not verified: live Vercel deployment, live Supabase project,
Cloudflare/Tailscale tunnel on the A10, or `dashboard.spec.ts` (needs the
Supabase fixture).

## Keep shell port and dashboard address in sync · 2026-12-16

- `xcore.sh`: `load_env` no longer clears `JARVIS_PORT` or
  `JARVIS_BOT_TOKEN` when the calling shell sets them. A value from the shell
  wins over the saved value in `env.sh`. Other managed values still clear as
  before so removed settings do not pass to the gateway.
- `xcore.sh`: when the gateway port is busy and `xcore` picks a new port, it
  updates `JARVIS_GATEWAY_URL` in `dashboard/.env.local` with mode 600. If the
  dashboard is running, it stops and says to start it again with
  `xcore dashboard`.
- `docs/OWNER_PRETEST_LINUX.md`: notes the dashboard address update.

Verified on host with temporary HOME/XCORE_HOME: shell `JARVIS_PORT=9123`
and `JARVIS_BOT_TOKEN` won over `env.sh`; a busy 8765 moved the gateway to
8766, saved the port, and updated `dashboard/.env.local` to port 8766.

## One-file setup in xcore.sh · 2026-12-16

- `xcore.sh`: setup now asks for all optional services in one run: Groq cloud
  key, Telegram bot token, and Supabase dashboard settings (project URL, public
  anon key, owner Auth UUID). Values are checked where possible. Pressing Enter
  keeps saved settings; typing `off` clears them.
- With Supabase values, setup checks the project, creates a dashboard gateway
  token with the dashboard scopes, writes `dashboard/.env.local` with mode 600
  and `$XCORE_HOME/dashboard-token.json` with mode 600, then offers to run
  `npm ci`, `npm run build` and start the dashboard on a free loopback port.
  Setup prints the two SQL migration files to run once in Supabase. It cannot
  create the Supabase project, owner user or run SQL without a service key.
- New `xcore dashboard` command builds if needed and starts the dashboard on
  loopback; `xcore dashboard stop` stops it. `xcore update` stops and restarts
  a running dashboard.
- Setup preserves extra lines already in `env.sh` (for example
  `JARVIS_WORKER_REPOS`) and saved gateway/dashboard ports, and clears managed
  values that were removed so old cloud keys do not pass to the gateway.
- Docs updated: `SETUP.md`, `README.md`, `docs/LINUX_OWNER_TESTING.md`,
  `docs/OWNER_PRETEST_LINUX.md`.

Verified on host with temporary HOME and XCORE_HOME: setup wrote env.sh with
mode 600, Telegram token, dashboard `.env.local` with mode 600, and dashboard
token file; the gateway answered and stopped; a second setup kept
`JARVIS_WORKER_REPOS`; `off` values cleared cloud key and removed
`dashboard/.env.local`. Not verified: live Supabase project, dashboard build
and start from setup, or interactive prompts on a terminal.

## Cloud answers chat directly · 2026-12-16

- `crates/jarvis-gateway/src/cloud/`: added a direct answer path for chat when
  cloud is enabled with automatic policy. It uses the same configured provider,
  redaction, secret checks, confirmation re-check, limits and budget accounting
  as queued cloud jobs, and records provider health. Ask and Never policies do
  not send synchronously.
- `crates/jarvis-gateway/src/lib.rs`: when cloud is ready and the offline brain
  asks for clarification, the gateway tries the configured cloud provider first.
  This answers greetings and open questions such as `hi`, `hii` and
  `who are you` with the cloud model instead of `Could you clarify?`. If a send
  was attempted but failed, it does not enqueue a duplicate copy. When no
  synchronous answer is available, the existing queued fallback still applies;
  with no complexity threshold set, unanswered questions queue as before.
- `xcore.sh`: the chat banner now says the Groq cloud is on instead of claiming
  the network is online.

New tests: direct_answer_uses_cloud_safely and
direct_answer_respects_switch_policy_and_health in `cloud::tests`.

Verified on host with the Rust checks and tests. Not verified against a live
Groq endpoint.

## Automatic free HTTP port · 2026-12-16

- `xcore.sh`: when starting the gateway, `xcore.sh` checks the requested HTTP
  port (`JARVIS_PORT`, default 8765). If it is busy, it uses the next free
  loopback port, prints a note, and saves `JARVIS_PORT` in the data directory
  `env.sh` with mode 600. This stops a busy port from blocking X start.
- `docs/OWNER_PRETEST_LINUX.md`: says that `xcore.sh` picks the next free port
  and where to find the saved `JARVIS_PORT` for the HTTP and dashboard steps.

Verified on host with temporary HOME and dummy listeners on 8765 and 8766:
setup and restart moved to 8767 and saved it in `env.sh`; `xcore status`
reached the gateway and `xcore stop` stopped it.

## Launcher remembers XCORE_HOME · 2026-12-16

- `xcore.sh`: the installed `xcore` launcher now sets `XCORE_HOME` to the data
  directory used during setup when `XCORE_HOME` is not set. An explicit
  `XCORE_HOME` still overrides it. Running `bash xcore.sh` refreshes the
  launcher for the current directory. This fixes a new terminal reporting
  "Not set up yet" and the follow-up setup trying to start a second gateway on
  busy port 8765.
- `docs/OWNER_PRETEST_LINUX.md`: says that the launcher keeps the setup
  directory, so exporting `XCORE_HOME` in every terminal is optional.

Verified on host with a temporary HOME and port: setup wrote a launcher that
remembered the temporary data directory; `xcore status` from a new environment
without `XCORE_HOME` reached the gateway, and `xcore stop` stopped it.

## Owner pre-test fixes · 2026-12-16

Fixed the failures seen during the first Linux owner pre-test on Omarchy:

- `scripts/setup-arch.sh`: Omarchy blocks direct `pacman -Syu` through its
  update guard. The script now detects Omarchy, installs missing packages with
  `pacman -S --needed` only, and points to `omarchy update` if install fails.
- `scripts/setup-ndk.sh`: normal runs save the `ANDROID_NDK_HOME` and
  `ANDROID_NDK_ROOT` exports once in `~/.bashrc`; the CI NDK test keeps its
  non-interactive behaviour.
- `tools/worker/worker.py`: the filesystem sandbox now creates a PID namespace
  with `--pid --fork` so mounting a fresh `/proc` works for unprivileged users
  on standard kernels. Mount failures print a clear message instead of the bare
  mount exit code 32.
- `crates/jarvis-gateway/src/cli.rs`: gateway startup errors now print the
  failed step before the status code (for example bind HTTP port, open the
  database files, lock `daemon.lock`, start the cloud worker) instead of only
  `503 Service Unavailable`.
- `scripts/pretest-linux.sh`: one command for the pre-test. It checks free disk
  space, runs tool setup, loads Rust, sets up the NDK, runs `check.sh`, the
  offline acceptance test and the worker tests, creates the private
  `$XCORE_HOME` alpha directory, then starts X.
- Docs (`OWNER_PRETEST_LINUX.md`, `OWNER_TEST.md`, `SETUP.md`, `README.md`,
  `RUNBOOK.md`): load `~/.cargo/env` only when `cargo` is missing, load the NDK
  exports after setup, note the free disk space needed for `check.sh` and the
  gateway start, and point to the one-command pre-test script.

Verified on host: `cargo fmt --check`, `cargo check -p jarvis-gateway
--all-targets`, `cargo clippy -p jarvis-gateway --all-targets -- -D warnings`,
the gateway binary build, a busy-port startup shows the new step message, the
worker tests pass and the NDK CI test passes. Not verified on a real Omarchy
host or with the full `check.sh` run here.

## Final RC owner-testing pass · 2026-12-15

Completed the unblocked final-pass work on host with synthetic data only:

1. **Model routing, privacy and failover** (`cloud/runtime.rs`, `cloud/mod.rs`,
   `providers.rs`, `lib.rs`): dynamic `Managed` provider reloads `gateway.db` on
   every authorization/prepare/send; target-specific limits; rotation only on
   rate/invalid/budget; manual never falls back; paused work resumes; offline-only
   blocks external chat, embedding and local-model endpoints; revoked provider
   credentials cannot be reused. Added six loopback live-runtime regression tests
   and the offline-only embedding guard test.
2. **Conversational memory** (`jarvis-brain`, `decisions.rs`): record decision,
   append another reason, concept query, question answers, original timestamp and
   provider switch/restart survival; stopword/synonym decision search.
3. **Calendar correctness** (`lib.rs`, `google.rs`): availability recheck before
   MCP and direct Google create/update, conflict refusal with fresh approval task
   and no write; tests for pre-write conflict, find-free and create/read-back.
4. **Worker hardening** (`tools/worker/worker.py`, `test_worker.py`): added a
   genuine filesystem sandbox using user+mount(+net) namespaces, minimal
   read-only root, chroot and only the disposable checkout writable at `/work`.
   Host files, `/tmp`, `/workspace` and inherited credentials are hidden;
   network is denied by default; CPU/RAM/NPROC/FSIZE limits, timeouts, process
   group kill and output bounds remain. Tests prove host sentinel file is
   unreachable and network connect fails by default; two-daemon failover/fencing
   test still passes.
5. **Linux installer and lifecycle** (`scripts/install-linux.sh`, `xcore.sh`,
   `tools/package-linux.sh`): no-root install from source checkout or extracted
   package; architecture/RAM/disk/checksum checks; first-run onboarding; commands
   for install/configure/start/stop/restart/status/chat/diagnose/backup/restore/
   update/uninstall; data mode 700 and env/backup mode 600. Clean package install
   with temp HOME/XCORE_HOME outside the repo passed, offline self-test passed,
   and source-checkout install passed (`calculate 9 * 9` -> 81).
6. **Backup, restore and Linux-to-A10 migration** (`migration.rs`, `archive.rs`,
   CLI `migrate-export/migrate-import/import`, `xcore backup/restore`): bundle
   preserves messages, facts, corrections, decisions, reminders, schedules, task
   history, embedding metadata/vectors; omits vault, keys, tokens, workers, leases
   and external queues; neutralizes pending reminders/schedules/jobs and cancels
   unfinished tasks; allows fresh-install bootstrap self-test footprint and
   refuses other non-empty targets. Unit test plus host rehearsal across three
   independent temp package installations passed: decision/reasons, task history,
   cancelled calendar task, reminder state `migrated`, and backup restore retained
   decisions/tasks with mode-600 files.
7. **Owner guides** (`LINUX_OWNER_TESTING.md`, `A10_DEPLOYMENT.md`,
   `LINUX_TO_A10_MIGRATION.md`, fixed `OWNER_PRETEST_LINUX.md`, updated
   `OPERATIONS.md`/README): vault reveal prompts privately immediately before
   reveal; task commands use ID from list; final Qwen/Qwen2.5-0.5B-Instruct and
   Stage 14 commands documented; migration/deployment checklists included.
8. **Release artifacts and CI**: Linux x86_64 package builder and GitHub Actions
   release-candidate workflow added (uploads workflow artifacts only, never
   publishes); Linux/ARM64/ARMv7 packages rebuilt from current source with
   refreshed docs, manifests and SHA-256 checksums. `file`/`readelf` confirm
   x86-64 ELF plus ARM64/ARMv7 native executables and no bundled DB/env/key/GGUF
   files.

Verification run in this pass:

- `bash scripts/check.sh` -> `ALL CHECKS PASSED` (cargo fmt check, clippy
  `-D warnings`, workspace tests, probe, model integrity, NDK tests, cargo deny
  licenses ok, canary `no leaks found`).
- Worker tests: `python3 -m unittest discover -s tools/worker -p 'test_*.py'` ->
  4 passed; `python3 -m unittest tools/worker/test_daemon.py` -> 1 passed.
- Training tests: `python3 -m unittest discover training` -> 21 passed.
- Dashboard: `npm run build` passed; `npx playwright test direct.spec.ts` passed
  (1 passed) with local Chromium/library/font paths.
- Package integrity: `cd dist && sha256sum -c SHA256SUMS` -> all OK.
- Clean Linux package install, source-checkout install, migration rehearsal and
  local backup/restore rehearsal passed as described above.

Not verified here (external/unavailable): live provider, Google, Telegram or
Supabase services; fine-tuned Qwen/embedding artifacts and real model inference;
real Supabase/Docker remote mailbox browser suite; live Oracle/OpenCode worker;
QEMU (not installed); ARM emulator; physical Galaxy A10. No QEMU or real-device
result is claimed.

## Owner Linux alpha pre-test guide · 2026-12-15

Added `docs/OWNER_PRETEST_LINUX.md`. It is one guided alpha test flow on Linux:
setup, launch with `xcore.sh`, connect through the interactive chat, direct CLI
and HTTP API, run the offline memory/vault/reminder/task/restart flow, connect
the dashboard in direct mode, run the Linux coding worker, and optionally pair
Telegram. It also includes pass/fail checkboxes, a sign-off table, cleanup and
a report template. Linked from `README.md` and `docs/OWNER_TEST.md`. Host guide
only; it does not claim any real A10 result.

## Offline acceptance and ARM evidence pass · 2026-12-15

Implemented and verified on host with real gateway routes and temporary SQLite files:

- Added `offline_acceptance_scenario_survives_restart_and_recovers` in
  `crates/jarvis-gateway/src/tests.rs`. It covers the complete offline
  sequence: disable connectivity, save a decision and reason, schedule a
  reminder, queue ten network-dependent coding jobs, cancel one, restart the
  gateway on the same database, recall the decision and source, recover a
  missed reminder offline, check task IDs and retry state, restore connectivity
  through worker registration, approve and complete eligible jobs with fenced
  lease/completion, deliver one result through Telegram, ignore a duplicate
  Telegram update, and confirm the cancelled job never leased or produced a
  patch.
- Added paired-owner asynchronous result notification on fenced worker
  completion. Secrets are refused before the Telegram outbox is touched.
- ARM artifacts were rechecked: NDK r26d and both Rust Android targets are
  installed; `tools/package.py` produced `dist/jarvis-0.1.0-aarch64.tar.zst`
  and `dist/jarvis-0.1.0-armv7.tar.zst` with SHA-256 checksums. `file` confirms
  ELF aarch64 and ELF ARM EABI5. QEMU is not installed here, so no emulator run
  was performed.
- Fixed stale ARM evidence lines in `IMPLEMENTATION_MATRIX.md` and
  `MASTER_CHECKLIST.md`.

Verification: targeted offline test passed; then `scripts/check.sh` and the
dashboard direct-mode browser test were run. No live service or phone result
is claimed.

## Route and canary test review · 2026-12-15

Added five gateway route tests covering providers/routing, Google accounts and
calls, embedding indexes, settings, backup status and worker lease/renew/
progress/cancel/complete/release. The tests plant the canary vault value and
check that provider keys, Google tokens, Google write arguments, worker
progress notes and settings/backup responses never return it. Fixed
`/v1/backup/status` to count pending operations from the gateway's open
`jarvis.db` instead of opening a path from the working directory.

Verification: `cargo test -p jarvis-gateway --lib` passed (59 passed, 1
ignored); `bash scripts/check.sh` passed, including fmt, clippy, tests, cargo
deny licenses and canary (`no leaks found`).

## Release-candidate hardening checkpoint · 2026-12-15

Implemented and checked on host with synthetic fixtures and temporary loopback services only:

1. **At-rest credential sealing** (`crates/jarvis-gateway/src/secrets.rs`):
   XChaCha20-Poly1305 sealing under a private `gateway.key` (mode 0600) or
   `JARVIS_STATE_KEY_FILE`; provider keys and Google refresh/access tokens are
   sealed; legacy plaintext rows migrate in place in `Gateway::open`; keys are
   never returned. Tests: `key_file_is_private_and_cipher_round_trips`,
   `migration_seals_legacy_provider_and_google_rows`.
2. **Routing chains and fallback** (`providers.rs`, `cloud/runtime.rs`):
   ordered chains per role, `provider:model` role targets, `Fallback` provider
   rotates only on Rate/Invalid/Budget; manual mode never falls back and
   offline-only never uses cloud; sensitive data stays local. Routes
   `GET /v1/routing`, `POST /v1/route`; CLI `routing`, `routing resolve ROLE`.
3. **Google application adapters** (`google.rs`): Calendar, Gmail, Drive,
   Docs, Sheets, Tasks, Contacts and Slides with minimum scopes; calendar
   duplicate check by `jarvisTaskId`; read-back verification; writes only from
   owner-approved `google` tasks. Routes `POST /v1/google/call`; CLI
   `google call|write`, `task add google`.
4. **Versioned embedding indexes** (`013.sql`, `indexing.rs`): independent
   provider/model/revision indexes with cursor-based incremental steps,
   content hashes, deletion propagation, rebuild, stale marking and storage
   usage; chat-model changes do not touch indexes. Routes
   `GET/POST /v1/indexing`; CLI `indexing`; background thread in `serve`.
5. **Worker fencing and daemon** (`014.sql`, `workers.rs`,
   `tools/worker/daemon.py`): unique attempt IDs, monotonic fences and
   renew/progress/cancel/release/complete endpoints; stale workers cannot
   complete reassigned tasks; daemon enrolls, registers, leases, renews,
   reports progress and enforces memory/CPU/process/file limits on the child.
   Host test `tools/worker/test_daemon.py` passed with two daemon processes and
   lease reassignment.
6. **Automatic Supabase sync health** (`state.sql`, `lib.rs`, `cli.rs`):
   `sync_status` rows, one-at-a-time guard, `GET /v1/backup/status`,
   `POST /v1/admin/sync`; background loop in `serve` when `SUPABASE_URL` is set.
7. **Dashboard control screens** (`dashboard/app/control.tsx`,
   `dashboard/app/dashboard.tsx`, `dashboard/app/api/direct/route.ts`):
   Providers, Routing, Local models, Embeddings, Google, Reminders, Backup and
   Settings views; expanded direct proxy allowlists; direct mode opens without
   a device report when no report exists.
8. **Browser end-to-end test** (`dashboard/direct.spec.ts`): starts a real
   temporary gateway, SQLite database and Supabase-compatible auth fixture;
   signs in, chats, checks Tasks, adds a provider (sealed key), views routing,
   creates an embedding index, checks Google and Backup, restarts the gateway
   and confirms the task and provider persist. Passed in this container with
   Chromium downloaded locally plus extracted library/font paths.

Verification: `cargo fmt --all -- --check` passed; `cargo clippy --workspace
--all-targets --locked -- -D warnings` passed; `cargo test --workspace
--locked` passed; `scripts/check.sh` passed all steps including `cargo deny
check licenses` and canary secret (`no leaks found`); `cd dashboard && npm ci
&& npm run build` passed; `npx playwright test direct.spec.ts` passed;
`python3 -m unittest tools/worker/test_daemon.py` passed.

Not verified: live provider, Google, Telegram, Supabase or Oracle calls; real
local model inference; ARM64/ARMv7 builds (no NDK or Rust Android targets);
QEMU; physical Galaxy A10 unavailable until 2027-01-09. `docs/openapi.json`
regenerated. See [IMPLEMENTATION_MATRIX.md](IMPLEMENTATION_MATRIX.md).

## Integrated provider, embedding, OAuth, calendar and backup checkpoint · 2026-12-15

Implemented and checked on host with synthetic fixtures only:

1. **Backup coverage and restore safety** (`crates/jarvis-storage/src/sync.rs`):
   added `decisions`, `fact_conflicts`, `tasks`, `task_events`, `workers`,
   `patches` to the backup table policy; `worker_leases` is explicitly
   device-local; restore turns running tasks into `unknown`, marks workers
   offline, clears leases and disables `log_*` triggers while restoring the
   archived oplog verbatim. Tests: `backup_policy_covers_every_table`,
   `restore_recovers_memory_tasks_and_unknown_work_safely`.
2. **Embedding metadata migration 012** (`crates/jarvis-storage/src/012.sql`,
   `lib.rs`, `retrieval/embed.rs`): provider, revision, quantization,
   normalization, content hash, indexing status and privacy class per chunk;
   migration is idempotent for already-upgraded databases.
3. **Provider manager, routing, local model and embedder**
   (`crates/jarvis-gateway/src/providers.rs`, `state.sql`): BYOK providers
   (groq/openai/openrouter/google/anthropic/xai/cerebras/local/custom), keys
   stored only in gateway state and never returned, routing modes and role
   assignments, local model registry with checksum/context/threads/memory
   limit, llama.cpp-compatible `LocalModel` with grammar, timeouts and idle
   unload, `GatewayEmbedder`. Routes `/v1/providers*`, `/v1/routing`,
   `/v1/embedding`, `/v1/models*`; CLI `jarvis providers`, `routing`,
   `embedding`, `models`. Cloud worker starts from the configured provider when
   present. Local model test uses a fake loopback endpoint, not real inference.
4. **Voice durable path** (`voice.rs`, `lib.rs`): physical-button and Telegram
   voice answers now create a task through `task_talk_confirmed` instead of
   calling the brain directly. Local vault confirmation stays on device.
5. **Shared Google OAuth accounts** (`accounts.rs`): PKCE S256, single-use
   state, offline refresh with rotation, serialized concurrent refresh,
   scope checks, revoked detection, multi-account, disconnect; tokens never
   listed or returned. Routes `/v1/google/accounts|authorize|complete|disconnect`
   and CLI `jarvis google`. MCP `oauth.google_account` uses the shared token.
6. **Calendar absolute approval and find-free-hour flow** (`lib.rs`): task
   creation resolves relative dates to an absolute start immediately; a
   `find_free` task merges busy intervals inside working hours, creates a
   child `create` task with absolute start/end waiting for approval, and
   read-back verifies id, title, start, end and time zone. CLI:
   `jarvis task add free TITLE WHEN`.
7. **OpenAPI** regenerated (`docs/openapi.json`); contract test uses a fresh
   token per unauthorized-route probe to stay outside the per-token rate limit.

Verification: `cargo test --workspace --locked` passed (exit 0) after these
changes. `cargo clippy --workspace --all-targets --locked -- -D warnings`
passed (exit 0). `scripts/check.sh` passed format, clippy, tests, probe, model
integrity, NDK and canary steps; it failed only at `cargo deny check licenses`
because the `cargo-deny` binary is not installed in this environment. No live
provider, Google, Supabase, real local model, ARM build, QEMU or A10 test was
run. See [IMPLEMENTATION_MATRIX.md](IMPLEMENTATION_MATRIX.md)
for evidence levels, remaining gaps and exact next commands.

Stage 16 packaging and host checks implemented. Release sign-off pending the long soak and Android verification below.

## Owner test guide and README refresh · 2026-12-15

Added:
- `docs/OWNER_TEST.md`: step-by-step owner checklist with commands,
  expected results, tick boxes, final sign-off table and clean-up steps.
- `docs/assets/logo.svg` and `docs/assets/banner.svg`: local Project-X logos.
- `README.md`: banner, logo, badges, table of contents, system, request and
  task lifecycle flowcharts, tech stack table, owner test link and updated
  documentation map.

Next action: run the steps in `docs/OWNER_TEST.md` on Linux and the real A10.
Do not mark A10 or live-service checks passed until measured.

## Project-X remaining software checkpoint · 2026-12-15

Implemented on the host and covered by tests:

- **Linux one-command launcher.** `xcore.sh` asks for a Groq API key with
  hidden input, builds the gateway, writes private settings to
  `~/.local/share/project-x/env.sh` (mode 600), starts the gateway in the
  background, installs the `xcore` command and opens a small terminal chat.
  With a key it turns cloud on with policy `always`, probe URLs and limits.
  Without a key it stays offline. Host test passed for setup, chat, stop and
  start with a fake cloud key; no live Groq call was made.

- **Provider-scoped context packet.** `POST /v1/context/packet` takes `query`
  and `provider` (`local`, `openai`, `anthropic`, `groq`, `xai`, `cerebras`).
  It returns confirmed facts and separate unconfirmed search records with source
  and time. It never returns a vault value and refuses a vault match. This is
  the bounded packet to use before a model call. The offline brain keeps its
  own retrieval path; cloud jobs stay separate.
- **Pausable morning brief.** Task kind `brief` is opt-in and paused by default.
  It calls up to four owner-configured MCP **read** tools. Defaults are
  `calendar`/`list_events` and `github`/`list_notifications`. It deduplicates
  seen lines in `brief_seen` (bounded to 512 rows) and reports only changes.
  `jarvis brief`, `jarvis brief pause`, `jarvis brief resume` and
  `jarvis brief run` manage it. The result is bounded and checked for vault
  bytes.
- **Read-only GitHub MCP guide.** [Stage 09](stage-09.md) documents a
  read-only remote GitHub MCP entry. Tool output remains untrusted data. No
  write tools are added.
- **Provider profiles.** [providers.md](providers.md) documents Groq, OpenAI,
  Anthropic, xAI and Cerebras profiles. `JARVIS_CLOUD_PROFILE` fills the API
  format and HTTPS endpoint only. The owner still supplies KEY, MODEL, policy,
  limits and `jarvis cloud on`. No profile enables paid overage or automatic
  upgrades.
- **Real Linux coding worker.** [tools/worker](../tools/worker/README.md) is a
  standalone Python 3 worker for a laptop or Oracle Free. It validates the job,
  makes a disposable checkout, removes git remotes, clears credentials from the
  environment, runs an optional owner-chosen backend (for example OpenCode) and
  owner-listed test commands as argv arrays, and writes `patch.diff` plus
  `report.json`. It never pushes or deploys. Network access is denied through
  Linux user and network namespaces by default. If namespaces are unavailable,
  an owner may set `network: true` for a trusted job.

Host evidence:

```bash
. "$HOME/.cargo/env" && cargo fmt --all -- --check          # exit 0
. "$HOME/.cargo/env" && cargo clippy --workspace --all-targets --locked --offline -- -D warnings  # exit 0
. "$HOME/.cargo/env" && cargo test --workspace --locked --offline  # exit 0; 106 passed, 0 failed, 3 ignored
python3 -m unittest tools/worker/test_worker.py                # exit 0; 3 tests passed
```

The worker test uses a fake local backend on the host. It proves the checkout,
credential clearing, patch and test reporting. No live OpenCode, Oracle Free,
GitHub MCP or calendar call was made.

Still open after this checkpoint:

- Live OAuth and real Google Calendar creation/read-back on a disposable test
  calendar. The calendar runner is still tested with a fake adapter.
- Live provider calls with a verified free entitlement and real GitHub MCP.
- Live Supabase backup, restore and dashboard login with a real owner account.
  The dashboard Tasks page still has only host route and build checks.
- Real A10 checks: ABI, memory, Magisk/SELinux, button audio, speech latency,
  heat, idle drain, reminder delivery while unplugged and offline, direct app
  MCP, upgrade/rollback and the 24-hour soak.
- A real worker run on Oracle Free or a laptop against a real repository.

## Project-X checkpoint · 2026-12-14

Product name is Project-X. Assistant name is X. Crate names, the repo slug and
CLI commands stay `jarvis`. See [PROJECT-X.md](PROJECT-X.md).

### Evidence seen in this session (host)

- `cargo build --locked -p jarvis-gateway --bin jarvis` passed on Linux x86_64
  with stable Rust 1.100.1.
- `cargo test --workspace --locked --offline` failed only in
  `jarvis-voice::tests::opus`, because this host has no `ffmpeg`. The test now
  skips with a message when `ffmpeg` is absent. After the change the workspace
  run reports 91 passed, 0 failed and 3 ignored (22 suites).
- `cargo fmt --all -- --check` and
  `cargo clippy --workspace --all-targets --offline -- -D warnings` pass.
- Gateway smoke test on Linux x86_64: `jarvis serve` in a new private directory,
  then `jarvis status` returned `{"status":"ready","models":"offline"}` and
  `jarvis doctor` returned the probe list. This is a host result.
- No credential, phone or live service was used. No A10 result exists.

### Implemented and tested on host

- Rust workspace, typed errors, `Secret<T>` redaction, platform traits with fakes.
- SQLite storage with numbered forward migrations, FTS5 and trigram indexes,
  oplog triggers, fact history and supersede, vault SHA-256 checks, forget,
  export, purge, snapshot and portable archive.
- Hybrid retrieval (BM25, trigram, int8 dense) with RRF and an abstention gate.
- Time parsing, cron, transactional reminder catch-up and one delivery key per
  occurrence.
- Service manager, resource governor, watchdog and admission control.
- Rules engine, validated fact extractor, generated router grammar, groundedness
  check and bounded conversation.
- Gateway with Unix-socket CLI, loopback HTTP API, owner-only Telegram with update
  deduplication, Argon2id PIN, cloud worker with two HTTPS provider formats and
  SQLite budget reservations.
- Android actions with risk checks and single-use confirmation.
- MCP server and client, stdio and HTTPS, scoped tools and audit.
- Encrypted Supabase backup and restore with resumable checkpoints.
- Dashboard with local encryption, RLS migration and Playwright scenario.
- Stage 14 synthetic training pipeline and GGUF packaging.
- ARM64 and ARMv7 release packages.

### Mocked or fixture only

- Calendar app control. No calendar client exists in the Rust crates. No live
  Google Calendar call was made.
- Dashboard agent. Only the Playwright fake agent implements the report and
  mailbox contract. The phone has no producer for it. The new direct-mode task
  view is real, but it needs a reachable gateway and a server token.
- Provider adapters. Tests use local fake HTTPS servers. No live Groq, OpenAI,
  Anthropic, xAI or Cerebras call was made.
- Local model. The llama.cpp path is a client and a profile. The tiny LoRA failed
  its quality gates and must not be deployed.
- Voice. Synthetic WAV fixtures and a laptop Whisper measurement only.
- Coding worker. A virtual workspace only. There is no real Oracle Free or Linux
  worker process.

### Missing

- Per-request provider-scoped context packet. Retrieval is filtered per channel,
  but there is no single context object that names the provider, the approved
  fields and the redaction set before model choice.
- Direct Google Calendar compatibility: OAuth renewal, server-driven approval,
  exact-argument approval and read-back.
- Durable workflow recovery: task rows now hold the channel, status, result,
  next action and approval count across restart. There is still no engine that
  re-runs a waiting task by itself, and no link from a task to a calendar write.
- Real coding worker, real dashboard producer and real A10 behaviour.
- Live service reachability probe that replaces the Wi-Fi icon check.

### Durable tasks and one pipeline · 2026-12-14

Implemented:

- SQLite migration 003 adds `tasks` and `task_events`. A task row keeps the
  kind, title, status, channel, result, next action, approval count and both
  timestamps. Every state change appends an event row in the same transaction.
  The triggers write to `oplog`, and `purge` now clears both tables.
- Allowed state edges are enforced in code: `queued`, `waiting_approval`,
  `running`, `done`, `failed`, `cancelled`, `unknown`. A late reply cannot
  reopen a finished task; the API answers 409.
- Task text is refused when it contains a vault value. The canary test covers
  the title and the result.
- One pipeline: `Gateway::task_talk` creates the task, calls the brain, then
  records `done` with the result or `failed` with a next action. The HTTP chat
  route, the Telegram owner path and the CLI (through the local socket) all use
  it. The dashboard can use the same authenticated routes through its producer.
- New routes and CLI commands: `GET/POST /v1/tasks`, `GET /v1/tasks/{id}`,
  `POST /v1/tasks/{id}/cancel|resume|approve`; `jarvis tasks`, `jarvis task ID`,
  `jarvis task ID cancel|resume|approve`. Telegram has `/tasks`.
- `docs/openapi.json` regenerated.

Commands and results on Linux x86_64, host only:

```bash
. "$HOME/.cargo/env" && cargo test --workspace --locked --offline
# 94 passed, 0 failed, 3 ignored (22 suites)

cargo fmt --all -- --check          # exit 0
cargo clippy --workspace --all-targets --offline -- -D warnings   # exit 0

cargo run --quiet -p jarvis-gateway --bin jarvis -- openapi > docs/openapi.json
```

Real socket check in a new private directory with `JARVIS_PORT=18765`:

```
jarvis chat "calculate 4 / 2"  -> {"id":1,"reply":"2","task":1}
# stop the server, start it again on the same directory
jarvis tasks                   -> one task, status "done", result "2"
jarvis task 1                  -> same record
jarvis task 1 cancel           -> 409 Conflict (done is terminal)
```

New tests: `tasks_survive_restart`, `tasks_never_store_vault_bytes` (storage)
and `one_pipeline_and_tasks_survive_restart` (gateway, reopens the same SQLite
files and checks the task ID, status, approval, cancel and resume).

Not done: no automatic resume loop, no task link to a calendar write, no
Telegram approval command, and no dashboard producer. No A10 result.

### Dashboard task view and bounded retention · 2026-12-14

Implemented:

- `Store::task_prune(now, keep_days, max_rows)` deletes finished tasks
  (`done`, `failed`, `cancelled`) older than the keep window, then keeps only
  the newest `max_rows` finished rows. Open work is never removed. Events are
  removed by the foreign-key cascade. Bad limits are refused.
- The gateway prunes at startup with `JARVIS_TASK_KEEP_DAYS` (default 30) and
  `JARVIS_TASK_MAX` (default 500). `POST /v1/tasks/prune` and
  `jarvis tasks prune` run it on demand.
- Dashboard direct mode: `dashboard/app/api/tasks/route.ts` checks the Supabase
  session against `OWNER_ID`, then calls the gateway with a server-only token.
  `GET` lists tasks; `POST {id, action}` sends `cancel`, `resume` or `approve`.
  The browser never sees the gateway token.
- Dashboard `Tasks` page shows the real status, kind, channel, approval count,
  next action and result, and has Approve, Cancel and Resume buttons. The page
  polls every 5 seconds. If direct mode is off, it says so.
- Dashboard header and title now say Project-X.

Commands and results on Linux x86_64, host only:

```bash
. "$HOME/.cargo/env" && cargo test --workspace --locked --offline
# 95 passed, 0 failed, 3 ignored
cargo clippy --workspace --all-targets --offline -- -D warnings   # exit 0

cd dashboard && npm ci && npm run build    # exit 0, /api/tasks is dynamic
```

Live route check with `next start` on port 18714 and a placeholder Supabase URL:

```
GET  /api/tasks, no token        -> 401 {"error":"denied"}
GET  /api/tasks, fake token      -> 401 {"error":"denied"}
POST /api/tasks, fake token      -> 401 {"error":"denied"}
```

The authorized path (real Supabase user, then gateway list and action) was not
run. It needs a live Supabase project and a reachable gateway. The UI was built
but not viewed in a browser.

New test: `task_retention_is_bounded` (storage). The gateway pipeline test also
calls `POST /v1/tasks/prune` and checks the response.

### Task recovery, Telegram actions and calendar link · 2026-12-15

Implemented:

- Startup recovery moves every `running` task to `unknown` with the note
  "restart: outcome unknown". A bounded loop then runs ready `chat` tasks:
  `queued`, `unknown` and approved `running` rows. It runs at startup, every
  30 seconds in `jarvis serve`, and on demand with `POST /v1/tasks/run` or
  `jarvis tasks run`. At most 20 tasks run per pass. Other task kinds stay
  queued until a runner for that kind exists.
- Telegram has `/approve ID`, `/resume ID` and `/cancel ID`. Only the paired
  owner can use them. An approved chat task runs in the next loop pass.
- Migration 004 adds a nullable `tasks.payload` column. The payload is checked
  for vault bytes like the title. A version 3 database upgrades in place.
- Calendar tasks: `POST /v1/tasks` with `kind=calendar`, `title`, `when` and an
  optional `duration_minutes` (15 to 480, default 30) and `server` (default
  `calendar`). A calendar task always waits for owner approval. After approval
  the runner calls MCP `create_event` with a stable `jarvis-task-ID` key, then
  `get_event` to read the event back. A lost or ambiguous write becomes
  `unknown` and is not retried automatically. The owner must check the calendar
  and explicitly resume the task. CLI: `jarvis task add calendar TITLE WHEN`.
- `jarvis doctor` now reports live reachability for configured services:
  Telegram when `JARVIS_BOT_TOKEN` is set, and cloud when the two HTTPS probes
  are set. A missing configuration reports null, not a guessed state.
- `docs/openapi.json` regenerated with `/v1/tasks/run` and the optional task
  fields.

Host evidence:

```bash
. "$HOME/.cargo/env" && cargo test --workspace --locked --offline
# 101 passed, 0 failed, 3 ignored
cargo fmt --all -- --check          # exit 0
cargo clippy --workspace --all-targets --offline -- -D warnings   # exit 0
```

New tests: `interrupted_tasks_recover_before_resume`,
`task_payload_migrates_from_version_three`,
`queued_and_interrupted_tasks_resume_after_restart`,
`telegram_task_actions_and_resume`,
`calendar_task_waits_for_approval_and_reads_back` and
`calendar_task_api_and_unknown_not_retried`.

The dashboard authorized task route was also checked on the host with a local
fake auth and gateway, not a live Supabase project:

```
GET  /api/tasks, no token        -> 401
GET  /api/tasks, bad token       -> 401
GET  /api/tasks, owner token     -> 200 {"items":[...]}
POST /api/tasks, approve         -> 200 {"ok":true}
POST /api/tasks, bad action      -> 400
```

Not done: no live Google Calendar or other calendar MCP server was called, so
OAuth, real event creation and read-back remain unverified. No live Supabase
session was used. No A10 result exists.

### Next command

```bash
. "$HOME/.cargo/env" && cargo test --workspace --locked --offline
```

Then run the A10 runbook on the real phone. Do not mark the phone verified from
host or QEMU output.

## Decision memory implementation · 2026-12-15

Implemented canonical decision memory end to end:

- Migration 005 adds a `decisions` table (subject, key, choice, reason, source,
  decided_at, confidence, superseded_by, deleted) with a live unique index,
  FTS5 index and oplog triggers. Version bumped from 4 to 5; migration paths
  from 0-4 upgraded in place.
- `Store::record_decision`, `Store::decision`, `Store::decisions`,
  `Store::decision_search`, `Store::forget_decision` in
  `crates/jarvis-storage/src/decisions.rs`, with vault-byte refusal and
  supersession of the previous live decision.
- Brain detects `decide ... because ...` / `I decided ... because ...` and
  records a decision; detects `why did I decide ...` and replies with the
  recorded choice, reason and source without inventing.
- Gateway routes `GET/POST /v1/decisions` with `memory:read`/`memory:write`
  scopes; OpenAPI regenerated.
- Host checks: `cargo fmt`, `cargo clippy --workspace --all-targets -D warnings`,
  `cargo test --workspace --locked --offline` all pass (0 failures).

See docs/MASTER_CHECKLIST.md for the full requirements map.

## Current state
Stage 13 dashboard implemented. See the Stage 13 handoff and docs/stage-13.md.
Stage 12 host checks passed. See the Stage 12 handoff and docs/stage-12.md.
Stage 11 host acceptance passed. See the Stage 11 handoff and docs/stage-11.md.
Stage 10 host implementation added. Firmware recordings and phone checks pending. Stage 08 implemented on host. See the Stage 08 handoff below. Parallel Stage 14 host smoke passed with failed model quality gates. See both handoffs below. Phone checks remain open.

## Done
- Rust workspace, CI, license gate, Secret redaction and platform adapters with fakes.
- Linux and ARM QEMU probe JSON checks, static API 28 hello on both Android targets, native engine build script and constrained no-op RSS measurement. See docs/stage-00.md for commands.

## Decisions and outstanding work
- See docs/QUESTIONS.md. Network probes require explicit targets. Audio uses completed PCM files. All A10 assumptions remain unverified.
- The native source trees were unavailable. The engine script still needs real builds against selected revisions. CI has only been exercised locally.
- Section 5 service workloads and Android boot memory are unavailable. Keep estimates until measured. See docs/metrics.md and docs/device-checklist.md.

## Next session
Read the assigned stage brief first after AGENTS.md and this file. Use the platform traits and preserve canary redaction. Do not use QEMU for performance or infer A10 capabilities from laptop output.

## Stage 01
Laptop acceptance passed on stage-01. Added jarvis-storage, numbered migration, FTS and oplog triggers, repositories, fact history, exact vault lookup with hash checks, forget, snapshot and portable archive CLI. Seven storage tests cover 500 seeded operations, canary isolation, migration/reopen, SIGKILL inside supersession, snapshot recovery, malformed import rollback and byte-identical portable round trips. scripts/check.sh passed.

Next session should read docs/stage-01.md and docs/QUESTIONS.md. Classify sensitive commands before logging or storage. JSON deliberately excludes vault data. Purge clears it. Full private snapshots preserve it. Oplog records IDs and operations without payloads. Real A10 validation remains in docs/device-checklist.md. Stage 02 has not started.

## Stage 02
Host acceptance passed including scripts/check.sh, secret canary, needle, release scan, LoCoMo category floors and QEMU AArch64 parity. Implemented deterministic routing, channel-gated vault retrieval, filtered hybrid search, resumable embedding and F0.5 tuning in jarvis-storage with loopback transport in jarvis-core. No new dependencies or migration. See docs/stage-02.md, QUESTIONS.md and metrics.md for safe defaults and reproducible measurements.

Only unique normalized vault names authorize a value after policy and integrity checks. Fuzzy and fragment results provide labels only. Next session must supply trusted per-request channel context, UTC time and tuned thresholds. Keep all query text private. Phone checks and live llama.cpp verification remain deferred. Reader accuracy and the owner's 200 hand-checked questions require readers and ingested data. Stage 03 has not started.

## Stage 03
Host acceptance complete. All four Stage 03 tests and scripts/check.sh passed including the canary. Added injected wall time and sleep, Android timezone lookup, English and numeric cron parsing, transactional ordered catch-up and independent channel retries. Existing Stage 01 schema suffices. See stage-03.md and QUESTIONS.md for DST and delivery choices.

Next session should preserve the single dispatcher and stable per-occurrence keys. Acknowledgement loss requires durable sink deduplication. Live transports, Android notifications and real suspend/NTP behavior remain unverified or deferred to their assigned stages. Stage 04 has not started.

## Stage 04
Nine host tests passed, including fake memory, time and pressure, process death, reaping, bounded replay and mock servers. scripts/check.sh passed with licenses and secret canary. Both Android ABIs passed cargo check only. See metrics.md for the idle release measurement.

Added jarvis-services, jarvisd, the Magisk watchdog and ci/governor.sh. Use the single synchronous manager and its local clients. Fail closed on unknown memory, expire unused hints after five seconds and never replay partially emitted text. See stage-04.md and QUESTIONS.md. A long request delays manager polling. The binary runs the heartbeat and monitor with optional startup hint. Event sources and actual model integrations remain outstanding. Verify the phone, privileges, endpoints, wrappers and thresholds per device-checklist.md before deployment. Stage 05 has not started.

## Stage 05
Implemented the mocked brain library with deterministic commands, validated fact extraction, generated router grammar, typed execution, bounded conversation, emergency retrieval, cited reader fallback, scripted recording/replay and a session cloud switch. Added storage helpers for bounded lists, cancellation, local questions and secret-byte checks. scripts/check.sh passed with loopback access, including the canary. See stage-05.md for syntax and integration and metrics.md for host evidence.

Next session should preserve trusted session boundaries and the separate vault reply type. Policy defaults are in QUESTIONS.md. Cloud starts off. Untrusted transcripts require clarification. Malformed routes cannot enqueue. Live model evaluation, confidence tuning and phone latency remain deferred in device-checklist.md. No live cloud transport, job dispatch or device controls implemented. Stage 06 has not started.

## 2026-12-14 · Security audit through Stage 05

See [security-audit.md](security-audit.md) for evidence and residual risks. Fixed public storage and export leaks, stale delivery, unauthorized fragment search, embedding and escaped prompt leaks, installer temporary files and the bundled SQLite memory advisory. Host scripts/check.sh and cargo deny check advisories passed. One release benchmark remains ignored. No new stage or transport implemented. Preserve the caller trust boundary until real authentication and transport checks exist. Private backups, existing copies and OS dump handling remain operational concerns.

## Stage 06 · 2026-12-14

Implemented jarvis-gateway, generated OpenAPI, scoped loopback and optional private-interface HTTP, Unix-socket CLI, persistent Telegram pairing, polling, update claims, outbox, Argon2id lockout, alerts and deletion. Extended storage for alias-preserving vault updates and queued question listings. Host scripts/check.sh passed with loopback access, including the canary, fake Bot API and real CLI socket round trip.

See stage-06.md and QUESTIONS.md for the permission model and limits. Telegram grants a one-time local reveal after PIN verification. Its temporary message contains only a notice. HTTP reveal stays denied. Keep the gateway database private and separate from portable recovery. The current brain adapter has no live model. Search falls back to lexical retrieval. SSE emits a completed reply. Voice, sync and MCP are authenticated unavailable routes. Device and live network validation are pending in device-checklist.md. Stage 07 has not started.

## Stage 07 handoff
Implemented jarvis-voice, local button and owner-only Telegram paths, sequential governor admission, local speech engines, privacy checks and optional public cloud adapters. Host gate and separate real Whisper measurement passed. See stage-07.md for activation and metrics.md for WER.
Speech uses restricted rules. Exact vault playback and cancellations require fresh local confirmation. Cloud is disconnected from private sources. No A10 results, live Telegram, cloud provider or real audio HAL verification. Recorded touch rejection and synthetic key tests need supplementing with owner traces. Next session should retain the voice privacy boundary and follow device-checklist.md. Stage 08 untouched.

## Stage 14 parallel training handoff

Host pipeline acceptance passed. The gateway jarvis binary exports the Rust contract. Training tools generate 23,000 synthetic examples, validate template-separated splits, train specialists or multi, resume checkpoints, convert PEFT to GGUF, score a local server and package versioned hashes. The CPU fixture passed the live Stage 5 clarification regression, 100 vault probes, packaging checks and scripts/check.sh including the canary. See docs/training-runbook.md and docs/metrics.md.

The tiny model failed quality gates. Do not deploy it. Use exported system messages as task tags, synthetic data only, exact cited spans for scoring, and keep smoke builds separate. Kaggle GPU training, optional API variation and Hub upload, production adapter quality, merged evaluation and phone checks remain unverified. Next training session should review synthetic diversity and action guards, run the production base on Kaggle, evaluate dev before test and retain the previous profile until device qualification. No Stage 15 work.

## Repository security review · 2026-12-14

Reviewed baseline 90c9794. [Findings and source evidence](security-review-2026-12-14.md) cover the seven requested boundaries. Fixed four high findings with regressions covering gateway process dumps, runtime directory ownership, voice confidence evidence and cross-origin forwarding of a training API key. No feature work. The CLI and daemon now require effective ownership and kernel dump controls. Host scripts/check.sh passed including the canary, all four training unit tests passed and cargo audit found no RustSec vulnerabilities. The loopback tests required an unrestricted host run. Android crash collection and real voice checks remain on the device checklist. Keep optional LAN disabled without transport encryption. No coding-agent runner exists to verify.

## Stage 08
Implemented the gateway cloud worker, two HTTPS provider formats, multi-target hysteresis, local masking and vault rejection, bounded agent tools and Android notification delivery. SQLite migration 002 adds persistent controls and budget reservations. The existing offline brain queue and Stage 07 speech traits are reused. No dependency changes.

Cloud starts disabled. Configure one provider and two HTTPS 204 targets as described in stage-08.md. Use one dispatcher per database. Ask mode requires an explicit job approval. Only rate-limit rejections retry automatically. Interrupted or ambiguous requests are surfaced as unknown. Completion and one notification are atomic in SQLite. A stable Android tag handles replay after a lost acknowledgement. Workspaces are ephemeral with optional read-only snapshots. See QUESTIONS.md for decisions.

Ten focused host tests and scripts/check.sh passed, including the canary scan. Live provider billing, device TLS, captive portals, mobile latency and Android tag replacement are unverified. See device-checklist.md and metrics.md. Keep the vault boundary and default-off controls intact. Stage 09 untouched.

## Stage 10 · Android control
Added jarvis-android, bounded Android Proc execution, owner-only device commands and common phrases, risk checks, dry runs, single-use confirmation, volume and brightness undo, local doctor probes and a scheduler notification adapter. The existing libc workspace dependency supplies nonblocking pipe flags without a new runtime. See stage-10.md for commands and limits.

The router suggests anchored actions only. Direct local requests alone can execute. Notifications use fixed text, screenshots are private and create-only, and no root escalation is attempted. Calls and SMS remain unavailable. The scheduler must select the adapter when running. Five host tests use representative responses. Real Android 11 recordings, permission checks, ROM-specific syntax and performance remain open in device-checklist.md. Do not infer capability from host tests or command help. Stage 11 untouched.

Host scripts/check.sh passed with loopback access, including the secret canary and licenses. jarvis-core passed cargo check for both Android ARM targets. No device execution.

## Repository security review · 2026-12-14

[Evidence and residual risks](security-review-current.md) cover all seven audit areas. Fixed decoded cloud tool arguments entering follow-up prompts and Telegram polling with a token subsequently stored in the vault. Both host regressions failed before repair and passed afterward. scripts/check.sh passed including the canary and licenses. Separate cargo audit found no advisories affecting 136 locked dependencies. No dependency changes. Android crash and notification checks remain deferred. A vault overlap suspends Telegram polling including pending deletes.

## Stage 09 MCP
Implemented the authenticated stdio and Streamable HTTP server, 12 tools, recent memory resource, bounded audit, external registry, subprocess and HTTPS clients, local router and cloud agent bridge. See stage-09.md for scopes, transport limits and commands. No new Rust dependencies. Local owner confirmation or explicit per-tool preapproval gates external side effects. Cloud access is separately opt-in. Reveal requires scoped local stdio plus confirmation and PIN. Cancellation is best effort for synchronous calls. Emergency lookup uses the existing pack.

Host MCP scope, malicious-output and offline tests passed. Python MCP SDK 2.3.0 exercised both transports and a laptop subprocess fixture. Live third-party HTTPS interoperability, native phone execution and two-client RSS remain unmeasured. Next session should read stage-09.md and device-checklist.md. Existing later-stage work was left in place. No Stage 10 work in this session.

Final host scripts/check.sh passed with loopback access, including lint, tests, licenses and canary scan.

## Stage 11 handoff
Manual address pairing with single-use code and mutual certificate pins, local revocation, per-request heartbeat, placement and local retry implemented in jarvis-services. Use the opt-in Cluster adapter or primary daemon pipe. Existing standalone callers remain local. B has no user database. Only explicitly transferable inference may leave A. Tier 2 requires benchmark approval and hard offline chat. No promotion or Stage 12 work.

scripts/check.sh passed including canary. ci/cluster.sh passed with two containers, synthetic embeddings, unpaired, wrong and expired certificate rejection, replay rejection, sensitive locality and mid-call B death. Real model performance, device health probes and two-phone testing remain open. See docs/stage-11.md and device-checklist.md.

## Stage 12 handoff
Implemented owner-scoped Supabase migration and Storage, gateway CLI, resumable encrypted checkpoints, recovery drill, mailbox polling with bounded Realtime wake-up, client-side chunk search and an optional selected pgvector mirror. scripts/check.sh passed including canary and licenses. Local Docker acceptance passed after restarting the scratch Kong proxy following a reset. CI has a separate backup workflow. See stage-12.md for exact commands, assumptions and retention.

The ID-only journal is checked against authenticated final row images. The encryption opt-out applies only to selected search data. Only status and snapshot commands are enabled. A scheduler must invoke sync and supply a current user JWT. No automatic token renewal, remote history pruning, continuous subscription or multiwriter merge. Browser logic tested under Node, interactive UI and real device measurements outstanding. See QUESTIONS.md and device-checklist.md. Stage 13 has not started.

## Stage 13 handoff
Next.js owner dashboard, RLS migration, authenticated encryption, production CSP, Playwright fake agent, and Lighthouse checks added. scripts/check.sh passed including the vault canary. Run dashboard/verify.sh separately from inside dashboard with disposable local Supabase fixtures per docs/stage-13.md.

Stage 12 devices, heartbeats and snapshots are readable. Other panels and edit requests depend on the new encrypted report and mailbox contract. Only a fake agent implements that contract so far. No production phone integration, hosted deployment, direct mode or automatic local vault provisioning. Keep API reveal denied. See QUESTIONS.md and device-checklist.md before connecting real data. No Stage 14 work.
Production build and Playwright passed on local Supabase with two accounts, including pending and result, RLS, XSS and local PIN checks. Lighthouse scores are in metrics.md. Test account tokens expire, so use fresh fixtures for later runs.

## Repository security audit through Stage 14
Reviewed 52363a5 across all seven requested areas in docs/security-review-current.md. Fixed high-risk crash dump exposure in backup/restore and storage CLI using shared fail-closed controls. Restore regression failed before and passed after. scripts/check.sh passed including canary with loopback access. npm audit clean. RustSec flagged nine transitive heapless warnings via faster-hex. Track upstream, review MCP preapprovals and dashboard response bounds, and verify Android crash collection per device checklist. No stage advanced.

### Stage 14 synthetic coverage follow-up

Expanded the generator to 100 split-disjoint families across four tasks, added --report and covered all 12 routes equally. Reader missing rate is 30%. Extractor no-fact evaluation now handles NOT_FOUND. Categories stay in family metadata as described in QUESTIONS.md. Rust schemas and runtime admission are unchanged. Full report, training unit tests and scripts/check.sh including the canary passed. Regenerate data before retraining. No adapter training or device measurements in this change.

### Stage 14 dataset quality fixes

Router now combines 30 constructions per tool with standalone fragments across ten domains. Reader values are shuffled before assigning names. The smallest Wi-Fi value was correct on 101 of 280 answerable pages in the generated bundle. Each split contains 150 birthday dates, with correction and document scenarios held out for dev and test. Five training tests passed. Updated the local bundle and checker, which now counts literal NOT_FOUND separately. Validated all 23,000 installed rows. No retraining or runtime changes.

### Stage 14 unattended Kaggle and dev exam

Added scripts/kaggle_train.sh and scripts/exam.sh, offline workflow tests, fp16 smoke/full trainer options, dev-only verification and a ranked dev report. The controller saves the active version for retries and stages only allowlisted bundle files. Synced the local bundle trainer. The exam prints a conditional packaging command only after both dev passes meet all four gates. Final test authorization remains separate. See docs/training-runbook.md and QUESTIONS.md.

Verified the local bundle including checkdata, both dry runs, 19 training tests with offline CLI/server doubles, ShellCheck and scripts/check.sh including the canary. No Kaggle submission, real model exam, test evaluation, packaging or device work. Real Kaggle permissions, mount layout, quota, checkpoint recovery and training performance remain unmeasured.

Stage 14 first upload — Kaggle returned 403 on missing dataset metadata. The controller now checks the authenticated owner search and permits private creation only on an explicit empty result. Read-only preflight passed and all 21 training tests passed. No upload or job submitted.

Stage 14 dataset versioning — Confirmed private status through read-only CLI metadata under info.isPrivate. Accept nested or flat explicit true, reject conflicting flags. All 16 workflow tests passed. The current Stage 15 SQLite changes blocked two schema tests, so all 21 tests and bundle verification were also run successfully against isolated committed Rust sources. No upload or GPU submission.

Recheck — The concurrent Rust build issue cleared. All 21 tests and the full bundle preflight now pass in the current checkout.

### Stage 15 — ingestion
Implemented laptop adapters, normalization, threading, temporal resolution, deduplication, entity rules, private candidate review, resumable embedding and v1 bundle publication. Storage CLI verifies and merges chunks transactionally with existing FTS and oplog triggers. See docs/ingestion.md for commands. The acceptance fixtures, 50k local run, 10k constrained import and scripts/check.sh including canary passed. See docs/metrics.md for measurements.
Keep private candidate data on the laptop. Approvals record owner decisions only. Use trusted transfer and matching local embedding profiles. No owner corpus was processed. Real embedding performance, Android import and own-data evaluation are pending in docs/device-checklist.md. Stage 16 untouched.

## Stage 16 — packaging and host verification, 2026-12-14

Built API 28 aarch64 and armv7 archives with pinned native sources, release profiles and diagnostics, manifest, SBOM, model fetch/resume, service.d install and uninstall. See OPERATIONS.md and SECURITY.md. No new Rust dependencies. ARMv7 uses NEON with llamafile disabled because upstream FP16 intrinsics failed to compile. S1 is opt-in, no automatic model downloads. Use 25 MB for size and idle RSS and 1 MiB fitted soak growth provisionally, as recorded in QUESTIONS.md.

Repository gate including canary and model downloader passed. Release workspace tests passed (90 plus the three ignored tests run separately with existing local fixtures). RustSec returned the same nine heapless warnings tracked in security-review-current.md. Both QEMU BusyBox installer tests passed with host binaries and Android command substitutes. Accelerated 10k persistence test passed. No real phone or full Android emulator result.

Pending for Stage 16 sign-off: run the full 24-hour soak and verify delivery separately, test both packages on Android with Magisk and the §20 checklist, measure Q4_K_M/Q4_0/Q5_K_M before choosing, and verify clean-machine reproducibility. The CLI wake lock covers foreground commands only. External capability checks remain manual where probes would require contact or credentials. Use service.d directly, no optional module zip. No Stage 17 work.

The full soak started as user unit jarvis-stage16-soak.service and was confirmed active. Inspect target/stage16-soak.log and the unit journal for completion before rerunning. Two builds with the same cache produced identical archive checksums.

### Repository security review after Stage 16

Reviewed 4cd5cb8 across all seven requested areas in docs/security-review-current.md. Fixed one high finding by restricting cloud MCP to discovery and owner-classified reads even when a local tool is preapproved. The regression failed before enforcement and passed afterward. scripts/check.sh passed with loopback access including licenses and canary. Cached RustSec data reported nine heapless warnings via faster-hex. Track upstream, browser response limits, tool classifications and the existing phone crash checks. No new dependencies or stage advancement.

### GitHub documentation — 2026-12-14

Replaced the build-kit README and added [the connection and flow guide](how-it-works.md). Verified gateway status and doctor in a temporary private directory on Linux using an ephemeral loopback port. scripts/check.sh passed with loopback access, including the canary. The Stage 16 soak was active at review. Check its final result and the outstanding Android, delivery, quantisation and reproducibility checks before sign-off. No runtime changes.

## Contradiction handling and task engine enhancements · 2026-12-15

Implemented:
- Migration 006: `fact_conflicts` table with open/resolved status.
- `Store::open_conflicts`, `Store::resolve_conflict`; `Store::fact` now records a
  conflict when a new value differs from the live fact.
- Brain `save_fact` asks for clarification when a conflict is open.
- Gateway routes `GET /v1/conflicts` and `POST /v1/conflicts/resolve`.
- Migration 007: task columns priority, depends_on, retries, max_retries,
  next_retry_at with conditional ALTER (idempotent).
- `Store::task_configure`, `Store::task_dependencies_done`,
  `Store::task_open_ready` (priority ordering, dependency gating, retry gating).
- Gateway `POST /v1/tasks` accepts priority, depends_on, max_retries.

Host checks: cargo fmt, clippy, cargo test --workspace all pass (0 failures).

## Task retry wiring, checkpoints, progress and full calendar workflow · 2026-12-15

Implemented:
- Gateway `run_task` retries failed chat tasks with exponential backoff
  (60s, 120s, ..., 1920s) while `retries < max_retries`; otherwise the task
  stays `failed`.
- `Store::task_retry` requeues a failed task with `next_retry_at`; the
  scheduler skips it until that time.
- Migration 008 (conditional ALTER): nullable `tasks.checkpoint` column.
- `Store::task_checkpoint` saves a progress checkpoint, refuses vault bytes and
  finished tasks, and records an event.
- Gateway routes `GET /v1/tasks/{id}/events` and
  `POST /v1/tasks/{id}/checkpoint`; task JSON now exposes priority, depends_on,
  retries, max_retries, next_retry_at and checkpoint.
- Calendar MCP workflow supports `create`, `update`, `cancel` and
  `availability` actions. Update reads the event back. Availability is a
  read-only `list_events` call and needs no approval. Writes still wait for the
  owner.
- OpenAPI regenerated; docs/MASTER_CHECKLIST.md updated.

New tests: `task_dependencies_priority_and_retry_backoff` (storage),
`calendar_update_cancel_and_availability` (gateway).

Host checks: cargo fmt, clippy, cargo test --workspace all pass (0 failures).

## Proactive brief periods and conflict lines · 2026-12-15

Implemented:
- Brief payload accepts `period` (`morning`, `evening`, `weekly`) and labels
  the result as Morning brief, Evening summary or Weekly review.
- System lines now cover failed tasks, tasks waiting for approval, open fact
  conflicts and pending reminders, all deduplicated and vault-checked.
- Compatible with the previous payload without a `period` field.

New test: `brief_evening_and_conflict_lines` (gateway).

Host checks: cargo fmt, clippy, cargo test --workspace all pass (0 failures).

## Coding worker protocol (registration, leasing, failover) · 2026-12-15

Implemented:
- Migration 009: `workers` and `worker_leases` tables. User version is now 9.
- `crates/jarvis-storage/src/workers.rs`: `worker_register`, `worker_heartbeat`,
  `worker_expire`, `workers`, `worker_release_expired`, `worker_lease` and
  `worker_complete`.
- Leases expire. An expired lease requeues the coding task so another worker can
  run it (workers never push or deploy). A busy worker cannot take a second task.
- Gateway routes under scope `worker`: `POST /v1/workers/register`,
  `/heartbeat`, `/lease`, `/complete`. `GET /v1/workers` uses scope `status`.
- `POST /v1/tasks` accepts `kind=coding` with a bounded `job` object and
  requires owner approval. Task JSON now includes `payload` for the worker.
- OpenAPI regenerated; docs/MASTER_CHECKLIST.md updated.

New test: `worker_lease_heartbeat_failover_and_complete` (storage).

Host checks: cargo fmt, clippy, cargo test --workspace all pass (0 failures).

## Worker repository allowlist and patch review · 2026-12-15

Implemented:
- Migration 010: `patches` table (pending, approved, rejected). User version is
  now 10.
- Coding task creation checks the job `repo` against `JARVIS_WORKER_REPOS`
  (comma-separated absolute paths). If the variable is unset, coding tasks are
  refused (fail closed).
- `Store::patches` and `Store::patch_decide`; `worker_complete` now accepts an
  optional patch (up to 512 KiB, vault-checked) and stores it as pending.
- Gateway routes `GET /v1/patches` and `POST /v1/patches/decide` with scope
  `tasks`. Approval records the owner decision only; nothing is applied,
  pushed or deployed.
- OpenAPI regenerated; docs/MASTER_CHECKLIST.md updated.

Host checks: cargo fmt, clippy, cargo test --workspace all pass (0 failures).

## Exact-argument approval binding · 2026-12-15

Implemented:
- Migration 011 adds nullable `tasks.approval_digest`. User version is now 11.
- `task_approve` stores a SHA-256 digest of the task kind, title and payload.
- `Store::task_approved_exact` checks that the current arguments still match
  the approved digest. The chat, calendar and brief runners refuse a changed
  task before any external call.
- `worker_lease` now accepts approved `running` coding tasks and skips tasks
  whose arguments no longer match their approval digest.

New test: `approval_digest_binds_exact_arguments` (storage).

Host checks: cargo fmt, clippy, cargo test --workspace all pass (0 failures).

## Dashboard control-center pages and integrations view · 2026-12-15

Implemented:
- Gateway `GET /v1/integrations` (scope `status`) lists configured external MCP
  servers: name, enabled, cloud flag, transport and tool count. It never returns
  tokens or credential URLs. Missing `mcp.json` returns an empty list.
- Dashboard `dashboard/app/api/direct/route.ts`: owner-checked proxy for an
  allowlisted set of read-only gateway paths, plus patch approve/reject.
- Dashboard pages: Approvals (tasks waiting approval), Calendar (calendar tasks),
  Workers (worker list and proposed patches with Approve/Reject), Integrations,
  Models, Device, and the existing Backups page.

Checked: `cargo fmt --all`, `cargo clippy --workspace --all-targets --locked
--offline -- -D warnings`, `cargo test --workspace --locked --offline` all pass
(0 failures). `cd dashboard && npm run build` passes; `/api/direct` and
`/api/tasks` are dynamic routes.

Not viewed: the pages were built but not opened in a browser. Direct mode needs
a reachable gateway and a server token. No live service was called.

## Review fixes · 2026-12-15

- Coding repo allowlist now rejects `.` and `..` path segments, so a repo path
  cannot escape an allowed prefix.
- Calendar availability now turns MCP text errors into a task failure or unknown
  state instead of returning an error and leaving the task running.
- `task_configure` returns false for a missing task and rejects malformed
  dependency lists. `POST /v1/tasks` validates priority, retries and
  dependencies before it creates the task.
- Simplified the dashboard patch buttons. Updated the checklist next actions.

Host checks: cargo fmt, clippy, cargo test --workspace and dashboard build pass.

## MCP app workflows, emergency disable and CI targets · 2026-12-15

Implemented:
- New `crates/jarvis-gateway/src/workflows.rs` with named MCP workflows:
  gmail_search, gmail_summarize, gmail_draft, drive_find, drive_get,
  tasks_list, tasks_create, notion_search, notion_get. Read workflows call the
  configured MCP server at once. Write workflows create an approval task
  (`kind=workflow`) and run only after owner approval. Exact arguments are
  checked and approval-bound.
- Gateway routes `GET /v1/workflows` and `POST /v1/workflows` (scope `tasks`).
  OpenAPI regenerated.
- `POST /v1/admin/disable` (scope `admin`) turns cloud off, pauses the brief and
  cancels open tasks in one call.
- `.github/workflows/ci.yml` adds a job that checks the
  aarch64-linux-android and armv7-linux-androideabi targets.
- docs/MASTER_CHECKLIST.md updated.

New test: `workflow_presets_and_approval_run` (gateway, fake adapter).

Host checks: cargo fmt, clippy and cargo test --workspace all pass (0 failures).

Not verified: live Gmail/Drive/Tasks/Notion servers, OAuth token renewal, and
the new CI job have not run yet.

## Longer workflow payloads and OAuth token renewal · 2026-12-15

Implemented:
- Workflow write payloads may now be up to 8192 bytes. A Gmail draft body may
  be up to 4000 characters and may contain newlines. Task payloads in storage
  accept up to 8192 bytes and allow newline, carriage return and tab. Tool call
  arguments to MCP servers may be up to 8192 bytes.
- MCP OAuth token renewal in `crates/jarvis-gateway/src/mcp/oauth.rs`. An
  `oauth` object in `mcp.json` with `token_url`, `client_id`,
  `refresh_token_env` and optional `client_secret_env` uses the refresh_token
  grant over HTTPS. Tokens are cached in memory until shortly before expiry.
  The owner still grants access and stores the refresh token in the named
  environment variable.
- Checklist updated. Added gateway test checks for a long Gmail draft and a
  local HTTP fake for OAuth refresh and token cache.

Host checks: cargo fmt, clippy and cargo test --workspace all pass (0 failures).

Not verified: a real OAuth provider and real Gmail/Drive/Tasks/Notion servers.

## Core memory, time, provider health and complexity routing · 2026-12-15

Implemented:
- A2 memory provenance and corrections. Safe user statements (facts, notes,
  decisions, corrections) are stored as original messages. Facts link to the
  source message, and `fact_provenance` returns value, learned time, event
  time, source text and links. `correct my <key> to <value>` applies an owner
  correction, closes open conflicts and keeps the old value in history.
  `where did you learn my <key>` returns the stored source.
- A4 temporal understanding. Fact statements accept trailing yesterday, today,
  last week, next week or `on YYYY-MM-DD` and store `event_time`. Retrieval
  understands last week, this week and next week date ranges.
- B7 provider health and quota. The cloud worker records ok, quota, budget,
  degraded and error states in the database. Rate limits requeue the job and
  cool down for 300 seconds. `GET /v1/status` exposes `provider_health`.
- B8 configurable routing by complexity. `JARVIS_ROUTE_COMPLEXITY` sets a word
  threshold. When set, inputs at or above it may use cloud synthesis; shorter
  inputs stay local. Unset keeps the previous behaviour.

New tests: provenance_correction_and_temporal, complexity_routing,
relative_week_ranges, quota state checks in breaker_and_cap.

Full checks: cargo fmt --all, clippy with -D warnings, and cargo test
--workspace --locked --offline all pass (0 failures).

Not verified on a live provider or the A10 device.

## Routing in the gateway, quota cooldown restart and dashboard pages · 2026-12-15

Fixed gaps from the last change:
- JARVIS_ROUTE_COMPLEXITY now acts in the real gateway flow. Gateway talk reads
  the cloud control row and policy, mirrors cloud state into the brain, and
  passes online/synthesis into the brain context. When a threshold is set and
  cloud is enabled, an unknown complex question is queued for cloud and the
  reply says it is queued. Shorter or non-question inputs stay local.
- A saved provider quota cooldown is reloaded after restart. The cloud worker
  reads provider_health.retry_at and keeps blocked_until set until it expires.

Dashboard item completed (host):
- Home page shows live gateway status, heartbeat, report counts and the
  direct/relay note.
- Chat page uses the real gateway in direct mode, shows shared chat task
  history, and falls back to the encrypted relay when direct mode is off.
- Memory page adds correction, provenance lookup and fact deletion tools in
  direct mode, plus encrypted edit requests and search.
- Settings page shows live gateway status with encrypted settings groups.
- Direct API allows GET /v1/tasks and owner-checked POST chat and fact delete.

New tests: gateway_complexity_routing_queues_only_complex_unknowns,
quota_cooldown_survives_restart.

Checks: cargo fmt, clippy with -D warnings, cargo test --workspace (0 failures)
and dashboard npm run build all pass. UI was not viewed in a browser. Live
Supabase, gateway and device paths were not tested.

## Review of gateway routing and dashboard components · 2026-12-15

- Removed the duplicate complexity threshold state from Gateway. The brain now
  owns the threshold and exposes routes_complex; the gateway fallback uses it.
- Chat page uses its own busy state, keeps a known direct mode on a temporary
  poll error, and limits questions to the direct API limit.
- Checks pass: cargo fmt, clippy -D warnings, cargo test (0 failures),
  dashboard npm run build. Next server returned HTTP 200 for the sign-in page.
- Browser UI verification was not possible: no Chromium binary and no
  .env.fixture for the local Supabase test data.

## Remaining host items: GitHub workflows, cancel checkpoint, reminders loop, onboarding, CI · 2026-12-15

Implemented:
- C2 GitHub MCP workflow presets: github_repo, github_issues, github_pr and
  github_ci are read calls; github_issue_create and github_pr_create wait for
  owner approval like other writes.
- D6 cancellation during execution: task_request_cancel cancels queued or
  waiting tasks and sets cancel_requested for running tasks. The task runner
  stops at the next checkpoint and late results cannot overwrite it.
- I9 gateway now runs the reminder scheduler loop and delivers reminder and
  schedule notifications through the Android Notifications adapter.
- K6 first-run output now lists the next steps after setup.
- K12 CI check job installs cargo-deny before scripts/check.sh; Android target
  job installs build tools.
- C9, E4 and I8 completed host status based on existing calendar/workflow
  approvals, cancellable voice pipes/buttons and battery/thermal governor
  tests.

Checks: cargo fmt, clippy -D warnings, cargo test --workspace (0 failures) and
bash -n xcore.sh. K12 still needs a green CI run. A10 device checks remain.

CI follow-up: Android target job uses the NDK and cargo-ndk so libsqlite3-sys can find clang for both ABIs.

K12 done: GitHub Actions ci run 49523099497 passed (check and android-targets).
Stage 00 workflow now uses setup-ndk instead of the missing sdkmanager command.

Cancellation follow-up: POST /v1/tasks/{id}/cancel cancels an approved running
task that is not executing yet at once, so pause and resume still work. A task
the runner is executing gets cancel_requested and stops at its next checkpoint.
Added cancel_executing_task_sets_checkpoint_flag; kept the pause/resume flow in
one_pipeline_and_tasks_survive_restart. ci/locomo.sh now names the jarvis-storage
package because two binaries are named jarvis.

Verified CI on 8fa21ac: ci run 49525779751 passed and Stage 00 run
49525779557 passed (NDK setup, locomo package name, Android builds, probe
emulation).

## Cortex evolution (2026-12-22)

Added crates `jarvis-graph`, `jarvis-agents`, `jarvis-cortex` and a canonical
change feed (storage migration 016, `user_version` 16) plus typed Cortex
operations on the existing Stage 11 mTLS transport.

Host checks: `cargo test --workspace --no-fail-fast` 211 passed, 0 failed
(graph 7, agents 7, cortex 19, storage 47); `cargo fmt --check` and
`cargo clippy --workspace --all-targets -- -D warnings` pass. Host benchmark
(debug, synthetic): 1k/5k records, see `docs/cortex/TEST_RESULTS.md`.
Not done: gateway chat routes, dashboard views, real model host adapter,
Android builds, phone tests. Details and state:
`docs/cortex/IMPLEMENTATION_STATE.md`, `docs/cortex/FINAL_REPORT.md`.

## 2026-12-24 — Cloud-first architecture change

The owner changed Project X to cloud-first intelligence with an offline
deterministic core. R1/local inference is preserved as an optional disabled
add-on. Provider routing, role-aware peer inference, agent configs,
setup/packaging, dashboard provider controls, docs and tests were updated and
verified on host (230 tests, E2E, setup test, Android archives, dashboard
build). Live cloud calls and physical phones are unverified. See
`docs/cortex/CLOUD_FIRST_ARCHITECTURE.md` and
`docs/cortex/RELEASE_READINESS.md`.
