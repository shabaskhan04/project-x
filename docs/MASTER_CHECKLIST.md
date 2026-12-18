# Project-X Master Requirements Checklist

Status legend: Done (host) = implemented and covered by host tests. Partial = some parts done. Open = not started. Deferred = needs device/credentials/live service.

> 2026-12-18 owner-confirmed setup classification: cloud, embeddings, dashboard, Telegram, voice, MCP tools and morning brief, Google accounts, Supabase backup and sync, encrypted relay, LAN access, laptop tools and the second A10 are **required** in the full setup. A local chat model is **optional and not needed**. The Linux coding worker is **optional and can be set up later**. The second A10 is still not wired into chat. See [IMPLEMENTATION_MATRIX.md](IMPLEMENTATION_MATRIX.md).

> 2026-12-15 final RC pass: earlier "Done (host)" rows below may describe older
> code. The current requirement-to-evidence table, gaps and exact next commands
> are in [IMPLEMENTATION_MATRIX.md](IMPLEMENTATION_MATRIX.md). The final pass
> added dynamic provider reload/offline-only guards, conversational decision
> memory, calendar conflict recheck/fresh approval, cross-install local backup
> and migration, filesystem+network worker sandboxing, no-root Linux package
> installer/lifecycle commands and refreshed Linux/ARM64/ARMv7 packages. No item
> is live-provider, QEMU or physical-A10 verified.l-A10 verified.

## Milestone A: Core memory, context and reasoning

| # | Requirement | Status | Files | Tests |
|---|---|---|---|---|
| A1 | Unified reasoning pipeline (rules, memory, local, cloud) | Done (host) | crates/jarvis-brain/src/lib.rs, crates/jarvis-gateway/src/context.rs | brain tests, context_packet_and_brief_routes |
| A2 | Canonical personal memory (original statements, timestamps, sources, corrections) | Done (host) | crates/jarvis-storage/src/lib.rs (FactProvenance, fact_source_set, fact_provenance, correct_fact), crates/jarvis-brain/src/lib.rs (safe original statements, "correct my ... to ...", provenance query) | provenance_correction_and_temporal |
| A3 | Decision memory (what decided and why) | Done (host) | crates/jarvis-storage/src/decisions.rs, crates/jarvis-brain/src/lib.rs, crates/jarvis-gateway/src/lib.rs | cargo test workspace (0 failures) |
| A4 | Temporal understanding (past/current/future) | Done (host) | crates/jarvis-brain/src/rules.rs (event_time from yesterday/today/last week/next week/on YYYY-MM-DD), crates/jarvis-storage/src/retrieval/mod.rs (last/this/next week ranges) | provenance_correction_and_temporal, relative_week_ranges |
| A5 | Context selection (permission-approved memories before reasoning) | Done (host) | crates/jarvis-gateway/src/context.rs | context_packet_and_brief_routes |
| A6 | Model independence (switching providers preserves memory/tasks/permissions) | Done (host) | crates/jarvis-gateway/src/context.rs (provider-scoped packet), providers.md | context packet test |
| A7 | Semantic search (local + optional cloud embeddings, model-specific indexes) | Done (host) | crates/jarvis-storage/src/retrieval/ | stage-02 tests |
| A8 | Contradiction handling (preserve conflicts, request clarification) | Done (host) | crates/jarvis-storage/src/lib.rs (fact_conflicts, open_conflicts, resolve_conflict), crates/jarvis-brain/src/lib.rs, crates/jarvis-gateway/src/lib.rs | cargo test workspace |

## Milestone B: Real AI provider integration

| # | Requirement | Status | Files | Tests |
|---|---|---|---|---|
| B1 | Groq Free with verified entitlement | Deferred | providers.md, crates/jarvis-gateway/src/cloud/ | needs live key |
| B2 | OpenAI-compatible endpoints | Done (host) | crates/jarvis-gateway/src/cloud/http.rs | fake HTTPS tests |
| B3 | Anthropic Claude | Done (host) | crates/jarvis-gateway/src/cloud/http.rs | fake HTTPS tests |
| B4 | xAI Grok | Done (host) | crates/jarvis-gateway/src/cloud/http.rs | fake HTTPS tests |
| B5 | Cerebras | Done (host) | crates/jarvis-gateway/src/cloud/http.rs | fake HTTPS tests |
| B6 | Local llama.cpp fallback | Done (host) | crates/jarvis-gateway/src/cloud/ | host checks |
| B7 | Automatic quota detection and provider health monitoring | Done (host) | crates/jarvis-gateway/src/cloud/mod.rs (quota, budget, degraded, error, ok; requeue with 300s cooldown), crates/jarvis-storage/src/cloud.rs (record_provider_health, provider_health), GET /v1/status provider_health | breaker_and_cap (quota state) |
| B8 | Configurable routing by task complexity | Done (host) | crates/jarvis-brain/src/lib.rs (set_route_complexity, JARVIS_ROUTE_COMPLEXITY word threshold) | complexity_routing |
| B9 | Strict free-only mode with hard spending restrictions | Done (host) | crates/jarvis-gateway/src/cloud/ | budget tests |
| B10 | Explicit waiting states when no eligible provider | Done (host) | crates/jarvis-gateway/src/cloud/ | host checks |

## Milestone C: Complete MCP application control

| # | Requirement | Status | Files | Tests |
|---|---|---|---|---|
| C1 | Google Calendar availability/create/update/cancel/verify | Done (host) | crates/jarvis-gateway/src/lib.rs (calendar_run), crates/jarvis-gateway/src/mcp.rs | calendar_task_* and calendar_update_cancel_and_availability tests (fake adapter) |
| C2 | GitHub issues/PRs/repo info/CI status | Done (host) | crates/jarvis-gateway/src/workflows.rs (github_repo, github_issues, github_pr, github_ci read; github_issue_create, github_pr_create write with owner approval) | workflow_presets_and_approval_run |
| C3 | Gmail search/summarize/draft | Done (host) | crates/jarvis-gateway/src/workflows.rs (gmail_search, gmail_summarize, gmail_draft), /v1/workflows | workflow_presets_and_approval_run (fake adapter) |
| C4 | Google Drive find/retrieve | Done (host) | crates/jarvis-gateway/src/workflows.rs (drive_find, drive_get) | workflow_presets_and_approval_run |
| C5 | Google Tasks create/manage | Done (host) | crates/jarvis-gateway/src/workflows.rs (tasks_list, tasks_create) | workflow_presets_and_approval_run |
| C6 | Notion knowledge retrieval | Done (host) | crates/jarvis-gateway/src/workflows.rs (notion_search, notion_get) | workflow_presets_and_approval_run |
| C7 | Other MCP servers discovery/permissions | Done (host) | crates/jarvis-gateway/src/mcp.rs, crates/jarvis-gateway/src/mcp/client.rs | mcp_protocol test |
| C8 | OAuth authorization and token renewal | Done (host) | crates/jarvis-gateway/src/mcp/oauth.rs (refresh_token grant from env, token cache, https only); mcp.json `oauth` object | oauth_refreshes_and_caches_token (local HTTP fake) |
| C9 | Server-initiated approval handling | Done (host) | crates/jarvis-gateway/src/lib.rs (calendar_run, workflow tasks wait for owner approval), exact approval digest check | calendar_task_*, workflow_presets_and_approval_run, approval_digest_binds_exact_arguments |
| C10 | Per-app and per-tool permissions | Done (host) | crates/jarvis-gateway/src/mcp.rs | mcp_local_scope_and_audit |
| C11 | Exact-argument approval binding | Done (host) | tasks.approval_digest, task_approve, task_approved_exact, gateway runners check the digest | approval_digest_binds_exact_arguments |
| C12 | Read-after-write verification | Done (host, calendar) | crates/jarvis-gateway/src/lib.rs (calendar_run) | calendar_task_waits_for_approval_and_reads_back |
| C13 | Duplicate-action prevention | Done (host, calendar) | idempotency_key jarvis-task-ID | calendar test |
| C14 | Reconciliation after lost responses | Done (host) | unknown state + manual resume | calendar test |
| C15 | Sandboxed subprocess execution | Done (host) | crates/jarvis-gateway/src/mcp/client.rs | host tests |
| C16 | Prompt-injection resistance | Done (host) | untrusted markers in MCP output | mcp tests |
| C17 | Credential isolation | Done (host) | Secret<T>, vault | canary tests |

## Milestone D: Persistent background task engine

| # | Requirement | Status | Files | Tests |
|---|---|---|---|---|
| D1 | State machine Created→...→Completed/verified | Done (host) | crates/jarvis-storage/src/tasks.rs | tasks_survive_restart |
| D2 | Multi-step task dependencies | Done (host) | crates/jarvis-storage/src/tasks.rs (depends_on, task_dependencies_done), crates/jarvis-gateway/src/lib.rs | cargo test workspace |
| D3 | Checkpoints for long-running work | Done (host) | crates/jarvis-storage/src/tasks.rs (task_checkpoint), crates/jarvis-gateway/src/lib.rs (/v1/tasks/{id}/checkpoint) | cargo test workspace |
| D4 | Automatic recovery after restart | Done (host) | crates/jarvis-gateway/src/lib.rs (task_recover, resume_tasks) | queued_and_interrupted_tasks_resume_after_restart |
| D5 | Bounded retries and retry counters | Done (host) | crates/jarvis-storage/src/tasks.rs (retries, max_retries, next_retry_at) | cargo test workspace |
| D6 | Cancellation during execution | Done (host) | crates/jarvis-storage/src/tasks.rs (task_request_cancel, cancel_requested), crates/jarvis-gateway/src/lib.rs (runner checkpoints, late result rejected) | cancel_running_task_stops_at_checkpoint, one_pipeline_and_tasks_survive_restart |
| D7 | Priority scheduling | Done (host) | crates/jarvis-storage/src/tasks.rs (priority, task_open_ready ordering) | cargo test workspace |
| D8 | Progress reporting | Done (host) | task_events, next_action, GET /v1/tasks/{id}/events, checkpoint | cargo test workspace |
| D9 | Deduplicated Telegram delivery | Done (host) | crates/jarvis-gateway/src/telegram.rs | telegram tests |
| D10 | Persistent task results and execution history | Done (host) | task_events table | tasks_survive_restart |

## Milestone E: JARVIS-style voice experience

| # | Requirement | Status | Files | Tests |
|---|---|---|---|---|
| E1 | Physical-button push-to-talk | Done (host) | crates/jarvis-voice/ | stage-07 |
| E2 | On-demand Whisper transcription | Done (host) | crates/jarvis-voice/ | stage-07 |
| E3 | Lightweight offline TTS | Done (host) | crates/jarvis-voice/ | stage-07 |
| E4 | Interruptible speech | Done (host) | crates/jarvis-voice/src/lib.rs (Pipes cancel checks), crates/jarvis-voice/src/device.rs (Interrupt action stops playback) | jarvis-voice tests; real audio device pending |
| E5 | Multi-turn conversation | Done (host) | crates/jarvis-brain/src/lib.rs (history) | - |
| E6 | Spoken confirmation for sensitive actions | Done (host) | crates/jarvis-voice/ | - |
| E7 | Telegram voice messages | Done (host) | crates/jarvis-gateway/src/telegram.rs | voice tests |
| E8 | Optional approved cloud STT/TTS | Done (host) | crates/jarvis-voice/ | - |
| E9 | Text fallback when audio fails | Done (host) | crates/jarvis-voice/ | - |

## Milestone F: Real coding worker

| # | Requirement | Status | Files | Tests |
|---|---|---|---|---|
| F1 | Authenticated worker communication | Done (host) | crates/jarvis-gateway/src/lib.rs (/v1/workers/*, scope `worker`), crates/jarvis-storage/src/workers.rs | cargo test workspace |
| F2 | Worker registration and health checks | Done (host) | worker_register, worker_heartbeat, worker_expire, GET /v1/workers | cargo test workspace |
| F3 | Job leasing and duplicate prevention | Done (host) | worker_lease, worker_leases table, busy-worker check | worker_lease_heartbeat_failover_and_complete |
| F4 | Safe worker failover | Done (host) | worker_release_expired requeues expired leases | worker_lease_heartbeat_failover_and_complete |
| F5 | CPU/RAM/disk/time limits | Done (host) | tools/worker/ | test_worker.py |
| F6 | Network isolation by default | Done (host) | tools/worker/ | test_worker.py |
| F7 | Repository allowlists | Done (host) | crates/jarvis-gateway/src/lib.rs (worker_repo_allowed, JARVIS_WORKER_REPOS) | cargo test workspace |
| F8 | Patch review and approval | Done (host) | migration 010 patches, patches/patch_decide, GET /v1/patches, POST /v1/patches/decide | worker_lease_heartbeat_failover_and_complete |
| F9 | No automatic pushes or deployments | Done (host) | tools/worker/README.md | - |

## Milestone G: Dashboard as real control center

| # | Requirement | Status | Files | Tests |
|---|---|---|---|---|
| G1 | Home page | Done (host) | dashboard/app/dashboard.tsx (Home: live gateway status, heartbeat, report counts, direct/relay note) | dashboard npm run build |
| G2 | Chat page (shared history, real gateway) | Done (host) | dashboard/app/dashboard.tsx (Chat direct mode via /api/direct /v1/chat and /v1/tasks history; relay fallback) | dashboard npm run build |
| G3 | Memory page (timeline, search, corrections, provenance, deletion) | Done (host) | dashboard/app/dashboard.tsx (MemoryTools: correct, source lookup, delete fact; search; encrypted edit requests) | dashboard npm run build |
| G4 | Tasks page (live progress, cancel, retry, resume, results) | Done (host) | dashboard/app/api/tasks/route.ts, dashboard/app/tasks/page.tsx | host build check |
| G5 | Approvals page | Done (host) | dashboard/app/dashboard.tsx (Tasks filtered by waiting_approval) | dashboard build |
| G6 | Calendar page | Done (host) | dashboard/app/dashboard.tsx (Tasks filtered by kind calendar) | dashboard build |
| G7 | Workers page | Done (host) | dashboard/app/dashboard.tsx (Workers: workers + patches with approve/reject) | dashboard build |
| G8 | Integrations page | Done (host) | dashboard/app/dashboard.tsx (Direct /v1/integrations), crates/jarvis-gateway/src/mcp.rs | dashboard build, cargo test |
| G9 | Models page | Done (host) | dashboard/app/dashboard.tsx (Direct /v1/status) | dashboard build |
| G10 | Device page | Done (host) | dashboard/app/dashboard.tsx (Direct /v1/nodes) | dashboard build |
| G11 | Backups page | Done (host) | dashboard/app/dashboard.tsx (snapshots list + restore steps) | dashboard build |
| G12 | Settings page | Done (host) | dashboard/app/dashboard.tsx (live gateway status plus encrypted-report groups and edit requests) | dashboard npm run build |
| G13 | Direct mode + encrypted relay mode | Done (host) | dashboard/app/api/direct/route.ts (owner check, allowlist, chat and fact delete), dashboard/app/dashboard.tsx (direct chat/history; encrypted relay fallback) | dashboard npm run build; live Supabase/device not tested |
| G14 | Telemetry page with device and API data | Done (host) | dashboard/app/telemetry.tsx, dashboard/app/api/telemetry/route.ts, crates/jarvis-gateway/src/telemetry.rs (`GET /v1/telemetry`: battery, temperature, CPU, memory, storage, uptime, API budget/health) | dashboard build, gateway telemetry test, temporary Playwright check; real A10 readings pending |

## Milestone H: Proactive personal assistant

| # | Requirement | Status | Files | Tests |
|---|---|---|---|---|
| H1 | Morning brief (daily agenda, deadlines, GitHub changes, failed tasks, commitments, follow-ups, conflicts, evening summary, weekly review) | Done (host) | crates/jarvis-gateway/src/brief.rs (periods, conflicts, failed tasks, approvals, reminders, MCP reads) | brief_opt_in_dedupes_and_pauses, brief_evening_and_conflict_lines |
| H2 | Opt-in, pause, quiet hours, deduplication | Done (host) | crates/jarvis-gateway/src/brief.rs | brief tests |

## Milestone I: A10 performance and Android reliability

| # | Requirement | Status | Files | Tests |
|---|---|---|---|---|
| I1 | Small persistent Rust gateway | Done (host) | crates/jarvis-gateway/ | - |
| I2 | SQLite bounded caches | Done (host) | crates/jarvis-storage/src/lib.rs (cache_size=-4096) | - |
| I3 | Local LLM load on demand, unload after use | Done (host) | crates/jarvis-services/ | stage-04 |
| I4 | Embeddings separate from chat | Done (host) | crates/jarvis-storage/src/retrieval/ | - |
| I5 | Whisper only during voice requests | Done (host) | crates/jarvis-voice/ | - |
| I6 | Lightweight local TTS default | Done (host) | crates/jarvis-voice/ | - |
| I7 | One heavy process at a time | Done (host) | crates/jarvis-services/ | - |
| I8 | Battery/thermal-aware scheduling | Done (host) | crates/jarvis-services/src/governor.rs (battery, charging, temperature, pressure), lib.rs background deferral | pressure_and_power |
| I9 | Reliable wake-capable notifications | Done (host) | crates/jarvis-gateway/src/cli.rs (reminder scheduler loop), crates/jarvis-android/src/lib.rs (Notifications adapter), storage scheduler dedupe/retry | scheduler tests; real wake on A10 pending device check |
| I10 | Magisk boot service with crash recovery | Done (host) | ci/, scripts/ | - |

## Milestone J: Security and privacy

| # | Requirement | Status | Files | Tests |
|---|---|---|---|---|
| J1 | Encryption at rest for sensitive local data | N/A (D12: no device encryption) | - | - |
| J2 | Vault values outside model context | Done (host) | Secret<T>, crates/jarvis-brain/src/lib.rs | canary tests |
| J3 | Encrypted backups and dashboard messages | Done (host) | crates/jarvis-storage/src/sync/, dashboard/ | stage-12 |
| J4 | Credential rotation and device revocation | Done (host) | crates/jarvis-services/ (pairing) | stage-11; second A10 compute node not wired to gateway yet |
| J5 | Explicit approval for external writes | Done (host) | crates/jarvis-gateway/src/lib.rs | calendar tests |
| J6 | Replay prevention for Telegram/dashboard | Done (host) | crates/jarvis-gateway/src/telegram.rs | telegram tests |
| J7 | Retrieved docs/MCP results untrusted | Done (host) | untrusted markers | mcp tests |
| J8 | Restrict root privileges | Done (host) | crates/jarvis-android/ | - |
| J9 | Redacted audit trail | Done (host) | audit, mcp_audit tables | - |
| J10 | Emergency disable controls | Done (host) | crates/jarvis-gateway/src/lib.rs (POST /v1/admin/disable: cloud off, brief paused, open tasks cancelled; purge) | cargo test workspace |
| J11 | Test restoration after phone loss | Deferred | docs/runbook-a10-jan9.md | device |

## Milestone K: Release engineering and installation

| # | Requirement | Status | Files | Tests |
|---|---|---|---|---|
| K1 | Verified ARM64 and ARMv7 packages | Done (host) | build-release.sh, release/ | stage-16 |
| K2 | SHA-256 checksums | Done (host) | release/ | stage-16 |
| K3 | Dependency inventory and license notices | Done (host) | deny.toml, LICENSE | check.sh |
| K4 | Linux installation and testing guide | Done (host) | SETUP.md, xcore.sh | host test |
| K5 | A10 installation script | Done (host) | scripts/, release/ | stage-16 |
| K6 | First-run onboarding | Done (host) | xcore.sh (hidden key prompt, self-test, next-step hints) | shell review; run on Linux by owner |
| K7 | Private credential configuration | Done (host) | xcore.sh, env.sh | - |
| K8 | Automatic service startup | Done (host) | ci/, Magisk service.d | stage-16 |
| K9 | Backup and restore procedure | Done (host) | crates/jarvis-gateway/src/backup.rs | - |
| K10 | Upgrade and rollback procedure | Done (host) | docs/OPERATIONS.md | - |
| K11 | Uninstaller preserving personal data | Done (host) | release/uninstall | stage-16 |
| K12 | CI verification for supported targets | Done (host) | .github/workflows/ci.yml and check.yml (cargo-deny, NDK/cargo-ndk Android checks, locomo package fix) | GitHub Actions ci run 49525779751 and Stage 00 run 49525779557 success on 8fa21ac |
| K13 | Device acceptance checklist | Done (host) | docs/device-checklist.md | - |

## Release-candidate hardening · 2026-12-15

Secret sealing, routing fallback, Google API adapters, versioned embedding
indexes, worker fencing/daemon, automatic sync health and dashboard control
screens are implemented and host verified. ARM64 and ARMv7 release archives are
built, packaged and checksummed. See `IMPLEMENTATION_MATRIX.md` for evidence
levels. Still blocked: live provider/Google/Supabase/Telegram checks, real local
model artifact, QEMU (not installed here), and the physical A10.

## Unblocked next actions
1. Run the physical A10 device checklist, including reminder delivery and wake behaviour (I9) and audio interruption (E4).
2. Run live checks that need credentials (Groq Free, Google, GitHub, Supabase). Do not claim A10 results from host or QEMU evidence.
3. Before each commit, run `cargo fmt --all`, `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`, `cargo test --workspace --locked --offline` and `cd dashboard && npm run build`.
## Turn pipeline, memory and cloud queue · 2026-12-17

| # | Requirement | Status | Files | Tests |
|---|---|---|---|---|
| T1 | Shared turn pipeline for button, Telegram and API | Done (host) | `crates/jarvis-gateway/src/lib.rs`, `crates/jarvis-storage/src/turns.rs` | Gateway pipeline tests |
| T2 | Durable turns with redaction, route, job, memory source and latency | Done (host) | `crates/jarvis-storage/src/015.sql`, `turns.rs` | Storage migration/canary tests |
| T3 | Explicit and auto memory capture with people/place/tags/time | Done (host) | `turns.rs`, `crates/jarvis-brain/src/lib.rs` | Examples A-D tests |
| T4 | Personal recall resolution and ambiguity clarification | Done (host) | `crates/jarvis-gateway/src/lib.rs`, `retrieval/` | Pronoun/place tests |
| T5 | Offline cloud queue with dedupe, TTL, cancel, expiry, single delivery | Done (host) | `crates/jarvis-gateway/src/cloud/`, `turns.rs` | Cloud queue tests |
| T6 | Cloud context off by default; opt-in recent context records `context_sent` | Done (host) | `crates/jarvis-gateway/src/lib.rs` | Recent context test |
| T7 | Voice freeform routing, sensitive confirmation, early heavy permit release | Done (host) | `crates/jarvis-voice/src/lib.rs`, `gateway/src/voice.rs` | Voice sequential test |
| T8 | Dashboard Conversations, Memory chunks, Queue, Voice, Workers/Nodes views | Done (host build) | `dashboard/app/dashboard.tsx`, `api/direct/route.ts` | `npm run build`; browser view pending |
| T9 | R1 required memory estimate and embedding auto-activation | Done (host) | `tools/standalone/setup.in`, `gateway/src/lib.rs` | Review; device memory pending |
| T10 | Real A10, live provider, live voice and Vercel checks | Deferred | `docs/device-checklist.md` | Device/owner |
