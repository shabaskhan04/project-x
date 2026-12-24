# Cortex implementation state

Updated: 2026-12-23, final software verification and Android release pass on
branch `freebuff/c21b5b1e858ef4dbc3e69af7`. Changes are committed locally as
checkpoints; nothing was pushed, deployed, published or installed on a phone.

See also: [RELEASE_READINESS.md](RELEASE_READINESS.md),
[INTELLIGENCE_EVALUATION.md](INTELLIGENCE_EVALUATION.md),
[A10_FIRST_BOOT.md](A10_FIRST_BOOT.md),
[BENCHMARK_RESULTS.md](BENCHMARK_RESULTS.md),
[DEPLOYMENT_GUIDE.md](DEPLOYMENT_GUIDE.md),
[REMAINING_LIMITATIONS.md](REMAINING_LIMITATIONS.md).

## Current state (host)

- **Gateway concurrency:** file-backed HTTP/Telegram/voice/background paths use
  detached per-request gateway sessions (`Shared::detached`/`session`) with
  their own SQLite connections and shared provider runtime; no global mutex is
  held across peer/network/model/tool/agent calls. Task status transitions are
  conditional SQL; running-task cancel is cooperative; orphaned `task_exec`
  rows are cleared at fresh open. `tests/concurrency.rs`: 7 passed.
- **Bridge:** mTLS peer client with circuit breaker, capability cache, bounded
  deadlines (4 s default, 6 s graph/capabilities, 20 s agent/workflow/sync) and
  local fallback.
- **Assistant pipeline:** deterministic intent routing; graph/agent calls only
  for eligible intents; vault and secrets refused; local path always works with
  Device B off.
- **Agents:** all eight built-ins run deterministic evidence-backed pipelines
  on Device A; optional model mode requires `JARVIS_CORTEX_AGENT_MODE=model`
  and `JARVIS_CORTEX_AGENT_CONFIRM=1`. Scoped tools only (no shell/vault/file
  tools); `mcp.call` fails honestly. `cortexd` runs `RuntimeHost` with real
  tools and optional local model/embedding endpoints or peer inference.
- **Model/embedding routing:** owner settings table `cortex_peer` (default
  off, daily token quota); ops `inference.request`, `inference.cancel`,
  `embedding.request`; routes `GET/POST /v1/cortex/peer`; `free_only` provider
  mode; Device B host reads `CORTEX_MODEL_*`, `CORTEX_EMBED_*`,
  `CORTEX_INFERENCE_PEER`.
- **Sync:** automatic incremental gateway push with adaptive batches
  (32→128→8), cooperative yields and 2 ms per-batch bound; `sync_all` capped at
  20,000 batches. 100,000-record host benchmark completed (`complete:true`,
  110.17 s sync, 100,000 relationships).
- **Notifications:** durable gateway `notifications` table with dedupe, vault
  refusal, Telegram outbox queue when an owner is paired, and
  `GET /v1/notifications` + `POST /v1/notifications/ack`; proactive suggestions
  and workflow `notify` steps are ingested on the scheduled tick.
- **Dashboard:** five live Cortex pages plus a notification inbox with
  acknowledge on the Proactive screen; `/v1/cortex/peer` and notification
  routes allowlisted; OpenAPI regenerated; `npx tsc --noEmit` passes.
- **Evaluation:** `cortex-eval` runs 238 deterministic scenarios — 232 passed,
  6 failed (original 200/200 plus 38/48 held-out; failures in paraphrase routing
  and temporal-correction extraction). `cortex-eval --live` through real R1:
  4/20 passed, reported separately.
- **Android release candidates:** engines (llama.cpp, whisper.cpp, espeak-ng)
  and Rust binaries (`jarvis`, `jarvisd`, `cortexd`, `cortex-bench`) built for
  `aarch64-linux-android` and `armv7-linux-androideabi` with NDK r26d. Primary
  and Cortex archives built with checksums; `ci/release.sh` passes.
- **Real model + Device B:** `r1_live` ran real R1 chat/embedding through a
  separate Device B process over mTLS; all 8 agents ran model mode on Device B
  (R1 emitted `{"tool":…}` instead of the agent protocol, so tools_called was
  empty).
- **Dashboard:** `direct.spec.ts` passed in Playwright with Ubuntu libs/fonts
  extracted to `/tmp/chromium-libs`; desktop Overview screenshot inspected.

## Still open / unverified

- Physical Galaxy A10 first boot, boot survival, SELinux, mTLS on phone,
  battery/thermal, 24-hour soak and phone benchmarks (Android archives exist
  but were not executed on a device).
- CI run of the GitHub Actions Android workflow (file validated locally; not
  executed in CI).
- Live cloud/provider calls, live Telegram delivery, live web search provider;
  live R1 local inference/embedding and host two-process Device B were run.
- Mobile dashboard layout screenshot inspection; R1 strict tool-JSON protocol
  compliance (R1 returns `{"tool":…}`; no scoped tool called in model mode);
  ignored `stage14_router` expected-JSON test fails against R1.
- Drag-and-drop workflow canvas, UTC-only schedules, Android client polling UI.
- `cargo audit`: exit 0, no vulnerabilities, 9 allowed `heapless` warnings via
  `faster-hex`, reviewed individually.

## Completed stages (host)

- Stage 17 — Repository audit and compatibility baseline.
- Stage 18 — Typed Cortex channel over mTLS cluster transport; `cortexd` CLI;
  gateway integration, peer inference/embedding ops and bounded deadlines.
- Stage 19 — SQLite temporal knowledge graph with multi-valued predicates and
  unconfirmed-value conflicts.
- Stage 20 — Incremental memory sync: migration 016 change feed, tombstones,
  idempotent apply, checkpoints, fingerprint, rebuild, vault redaction;
  bounded/adaptive batches.
- Stage 21 — Hybrid retrieval and bounded context packets with RRF, privacy
  policy twice, local fallback, vault scan.
- Stage 22 — Universal agent runtime with validated TOML/JSON definitions,
  allowlists, approval, write ledger, budgets, loop protection, schema checks,
  untrusted-output handling; deterministic Device A pipelines and extra scoped
  tools.
- Stage 23 — Eight built-in specialized agent definitions and deterministic
  extraction.
- Stage 24 — Sequential dependency/condition/checkpoint orchestrator with
  retries and aggregation (cross-device worker-task placement not implemented).
- Stage 25 — Durable typed workflow engine with seeded workflows, wait and
  approval checkpoints, schedule/event/manual triggers, error branches.
- Stage 26 — Opt-in proactive rules with quiet hours, daily limit, dedupe,
  snooze, dismiss, evidence and inferred flags; durable delivery.
- Stage 27 — Dashboard Cortex pages: overview, knowledge graph, agents,
  workflows (JSON editor), proactive + notification inbox (drag-and-drop canvas
  absent).
- Stage 28 — Resource profiles, 350 MiB reserve, heavy gate, bounded buffers,
  release benchmark binary, evaluation binary; Android install script and CI
  workflow written (local execution blocked).

## Key files added in the production readiness pass

- `crates/jarvis-gateway/src/peer.rs` — owner-gated peer inference/embedding.
- `crates/jarvis-gateway/src/agents_local.rs` — deterministic agent pipelines
  and scoped tools.
- `crates/jarvis-gateway/src/notify.rs` — durable notification delivery.
- `crates/jarvis-gateway/src/evaluation.rs`,
  `crates/jarvis-gateway/src/bin/cortex-eval.rs` — 200-scenario evaluation.
- `crates/jarvis-gateway/tests/concurrency.rs` — non-blocking gateway tests.
- `crates/jarvis-cortex/src/host.rs` — production `cortexd` host with tools and
  local/peer model adapters.
- `docs/cortex/RELEASE_READINESS.md`,
  `docs/cortex/INTELLIGENCE_EVALUATION.md`,
  `docs/cortex/A10_FIRST_BOOT.md`.

## Database changes

- Gateway state: `task_exec`, `cortex_peer`, `notifications` (+ pending index).
- `cortexd`: existing `cortex.db`/`graph.db` schemas; no new migration
  requirement in this pass.
- `jarvis-storage`: unchanged migration 016 from the earlier pass.

## Passed checks (this pass)

- `cargo test --workspace --no-fail-fast`: passed, 0 failed, 3 ignored
  environment-gated tests (see `TEST_RESULTS.md`).
- `cargo test -p jarvis-gateway --test cortex_e2e`: 2 passed.
- `cargo test -p jarvis-gateway --test concurrency`: 7 passed.
- `cargo run -p jarvis-gateway --bin cortex-eval`: 200/200 passed.
- `cargo fmt --all -- --check`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed.
- `cargo audit`: exit 0, no vulnerabilities, 9 allowed transitive warnings.
- `cargo deny check`: passed.
- Dashboard `npx tsc --noEmit`: passed.

## Cloud-first update (2026-12-24)

- Cloud-first provider routing implemented in `providers.rs`: Gemini endpoint
  kind, `cost` defaults to `unknown`, `automatic`/`cost_optimized` order
  cloud-first (free, unknown, local) and exclude explicit paid, `free_only`
  selects only explicit free/loopback. Role-aware provider config and
  `answer_with_context_role` added; peer `inference.request` accepts validated
  `role`; all eight agents allow cloud + auto routing with role mapping.
- Device B agents are cloud-first through Device A by default, with deterministic
  fallback; local Device B chat endpoints require `CORTEX_LOCAL_AGENT=1` or
  `CORTEX_AGENT_MODE=local`. Device A cloud agent attempts are default with
  deterministic fallback; `JARVIS_CORTEX_AGENT_MODE=model|cloud` is strict and
  `JARVIS_CORTEX_AGENT_CONFIRM=0` opts out. Reply parsers accept
  `{tool,arguments}` as an action alias.
- Setup/packaging/dashboard/docs updated: setup provider kinds (Groq default,
  Gemini, OpenRouter, Cerebras, OpenAI, custom), optional embeddings/voice,
  Primary without llama binaries/profiles, separate optional local inference
  add-on, dashboard provider cost class and Gemini kind, `ci/release.sh`
  validation, env examples.
- Verified: 230 workspace tests, clippy/fmt, provider/peer/cortex parser tests,
  two-process `cortex_e2e` with fixture model, `ci/xcore-setup-test.sh`,
  dashboard typecheck/build, Android builds/archives, `ci/release.sh`, and
  no-llama-server memory profiles. Not verified: live cloud calls, physical
  phones, streaming, real R1 re-run on the cloud-first host.
