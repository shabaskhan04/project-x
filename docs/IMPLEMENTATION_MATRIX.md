# Requirement-to-implementation matrix (2026-12-15, final RC pass)

## Setup requirement classification · 2026-12-18

Owner-confirmed classification for the full setup:

| Item | Classification |
| --- | --- |
| Cloud provider | Required. User sets it up. Offline rules, memory, reminders and queue still work without network. |
| Embeddings | Required. |
| Dashboard | Required. |
| Telegram bot | Required. |
| Voice | Required. |
| MCP tools and morning brief | Required. |
| Google accounts and OAuth | Required. |
| Supabase backup and sync | Required. |
| Encrypted relay mode | Required. |
| LAN HTTP access | Required. Use only on an encrypted network. |
| Laptop tools (ingestion, training, `web/` viewer) | Required. |
| Second A10 compute node | Required target. Setup checks `jarvis nodes` and reports the node as paired only when one is listed; pairing is host-tested only and not wired into chat yet. |
| Local chat model (R1/Qwen) | Optional. Not needed. |
| Linux coding worker | Optional. Can be set up later. |

## Turn pipeline, memory and cloud queue pass · 2026-12-17

| Area | Implementation | Files | Verification |
| --- | --- | --- | --- |
| Shared turns | `answer_turn` for button, Telegram and API; migration 015 `turns` table with redaction and route/job/memory metadata | `crates/jarvis-storage/src/015.sql`, `turns.rs`, `crates/jarvis-gateway/src/lib.rs` | Storage and gateway tests; `scripts/check.sh` |
| Memory capture | Explicit and auto capture with people/place/tags/time; personal recall resolves recent pronouns/places and asks clarification when ambiguous | `crates/jarvis-storage/src/turns.rs`, `retrieval/mod.rs`, `crates/jarvis-brain/src/lib.rs` | Examples A-D and ambiguity tests |
| Cloud queue | Gateway-owned queue with preflight, dedupe, TTL, cancel, expiry, single delivery, failed-attempt no duplicate, opt-in recent context | `crates/jarvis-gateway/src/cloud/`, `lib.rs` | Gateway cloud tests; fake provider |
| Voice | Freeform speech to shared pipeline; local sensitive confirmation; heavy permit/governor released before router/memory/cloud/TTS | `crates/jarvis-voice/src/lib.rs`, `crates/jarvis-gateway/src/voice.rs` | Voice sequential test; gateway tests |
| Dashboard | Conversations, Memory chunks, Queue cancel, Voice status, Workers/Nodes; Chat badges; direct allowlist | `dashboard/app/dashboard.tsx`, `api/direct/route.ts` | `npm run build`; Playwright not rerun (Chromium missing) |
| Docs/setup | R1 `--required-mb 700`; embedding auto-activation; docs for defaults and estimates | `tools/standalone/setup.in`, `docs/`, `SETUP.md` | Review; host checks |

Checks run: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --no-fail-fast`, `sh scripts/check.sh`, `cd dashboard && npm run build`, `sh ci/locomo.sh` (single-hop 0.437, temporal 0.492, multi-hop 0.124, open-domain 0.140 recall@6). Not verified: real A10, live provider, real speech/embedder memory, browser view of new dashboard pages, Vercel deployment.


Evidence levels: Planned, Implemented, Unit tested, Gateway integrated,
Fixture verified, Host verified, Browser verified, Live-provider verified,
ARM build verified, QEMU verified, Real-A10 verified, Release ready.

No live provider, Google, Telegram, Supabase, Oracle, fine-tuned Qwen or Galaxy
A10 result exists in this session. Host, browser and worker checks use temporary
SQLite files, loopback fixtures and synthetic secrets only. Every unverified
level has a remaining blocker below.

| Requirement | Implementation | Entry point | Verification level | Remaining blocker |
| --- | --- | --- | --- | --- |
| Unified request lifecycle | Brain + durable `tasks`; CLI, voice, Telegram and dashboard enter the same pipeline; offline acceptance scenario covers decision, reminder, 10 jobs, cancel, restart, recovery, Telegram delivery and duplicate ignore | `/v1/chat`, `/v1/tasks`, Telegram, voice | Gateway integrated, Host verified (`offline_acceptance_scenario_survives_restart_and_recovers`) | No single consolidated voice+dashboard+Telegram browser test; live Telegram token absent |
| BYOK providers and at-rest sealing | `providers.rs`; keys sealed with XChaCha20-Poly1305 (`gateway.key`, mode 0600); legacy rows migrate; keys never returned | `/v1/providers*`, CLI providers | Unit tested, Gateway integrated, Browser verified (direct add provider) | Live provider keys absent |
| Dynamic routing, privacy and failover | Dynamic `Managed` cloud provider reloads `gateway.db` on every authorization/prepare/send; target-specific limits; rotation only on Rate/Invalid/Budget; manual never falls back; offline-only blocks external chat/embedding/local endpoints; paused work resumes | `cloud/runtime.rs`, `cloud/mod.rs`, `providers.rs`, `/v1/routing`, `/v1/providers*` | Unit tested, Gateway integrated, Host verified (`cloud::runtime::live_tests`: key/model change, offline-only/disable/queued resume, removed provider, manual no fallback, fallback own model/key/limits, budget fallback; `offline_only_blocks_external_embeddings`) | Live multi-provider failover absent |
| Conversational personal memory | Canonical facts/decisions/chunks; conversational decision extraction, reason append, concept/synonym search, original timestamp/source; provider switch/restart preserve eligibility | Chat pipeline, `/v1/decisions`, `/v1/context/packet`, `/v1/memory/search` | Gateway integrated, Host verified (`conversational_decision_memory_sequence`, `personal_memory_chat_survives_restart_and_provider_switch`; clean-install rehearsal Rust reasons) | Live model quality/embedding quality not measured |
| Qwen2.5-0.5B local model | `LocalModel` HTTP runtime with grammar, timeouts, memory check, one process slot, checksum registration, enable/test/rollback; exact install commands in OPERATIONS | `/v1/models*`, CLI `models` | Unit tested with loopback fixture; Browser verified (models page) | Fine-tuned GGUF artifact absent; real inference not run |
| Stage 14 training/eval | Existing pipeline (dataset, LoRA, export, manifest, verify, eval, exam, benchmark) preserved; commands verified by Python tests | `training/*`, `scripts/exam.sh`, `training-runbook.md` | Unit tested (21 Python tests) | Real training/eval artifact and GPU run absent |
| Embedding indexes | Migrations 012/013; independent model/revision indexes, cursor incremental indexing, content hash, deletion propagation, rebuild, stale marking; chat-model switch independent | `/v1/indexing`, `/v1/embedding`, CLI indexing/embedding | Unit tested (`incremental_index_rebuild_and_deletion_propagation`, `model_mismatch_marks_stale_without_writing`), Browser verified (create index) | Real local/cloud embedding model call absent |
| Shared heavy-resource coordination | Existing one local-model child slot, memory checks and idle unload; jarvis-services single heavy engine slot/governor | `providers.rs`, `jarvis-services` | Unit tested / Implemented | Cross-engine STT+LLM+embedding contention not measured on A10 |
| Google OAuth accounts | `accounts.rs`: PKCE S256, single-use state, offline refresh/rotation, revocation detection, multi-account, sealed tokens | `/v1/google/*`, CLI google | Unit tested, Gateway integrated, Browser verified (accounts page) | Owner Google client and live consent absent |
| Natural-language app adapters | Shared Google Calendar/Gmail/Drive/Docs/Sheets/Tasks/Contacts/Slides; minimum scopes; writes require approval-bound tasks and read-back; natural-language gateway pipeline test | `/v1/google/call`, `POST /v1/tasks`, CLI task add google | Unit tested, Gateway integrated, Fixture verified (`natural_language_requests_use_the_gateway_tool_pipeline`, Google write approval tests) | Live Google account and disposable test calendar absent |
| Calendar free-hour and conflict correctness | `find_free` merges busy intervals and binds absolute approval; MCP and direct Google recheck availability immediately before create/update, refuse occupied slots, propose fresh approval task without writing; read-back verifies fields; lost responses become unknown | `POST /v1/tasks` (`find_free|create|update|cancel|availability`), Calendar adapters | Unit tested, Gateway integrated, Fixture verified (`calendar_create_refuses_an_occupied_slot_before_writing`, `calendar_conflict_after_approval_proposes_fresh_approval_without_writing`, find-free/read-back tests) | Live calendar and token expiry/restart writes not run |
| Durable tasks, reminders and morning brief | States, retries, leases, fences, outbox, dedupe, cancellation, restart recovery; opt-in brief dedupe/quiet hours/pause/resume/missed recovery | `/v1/tasks/*`, `/v1/brief`, CLI tasks/reminders/brief | Gateway integrated, Fixture verified, Browser verified (task survives restart) | Physical A10 delivery checks pending |
| Voice / Telegram / Android | Voice persists task before brain; owner-only paired Telegram text/approval/denial/status/async delivery; duplicate update ignored | `/v1/voice/*`, Telegram step | Fixture verified (pairing, result delivery, duplicate ignored, offline reminder) | Real STT/TTS engine, live token, physical A10 |
| Worker isolation, fencing and failover | Migration 014 attempt/fence; gateways revalidate leases and reject stale completion; daemon leases/renews/progress/cancels; worker sandbox uses user+mount+net namespaces, minimal read-only root and chroot with only disposable checkout writable at `/work`, cleared env/credentials, CPU/RAM/NPROC/FSIZE limits, timeout/process-group kill, bounded output; network denied by default and explicit `network: true` allows only network, not host files | `/v1/workers/*`, `tools/worker/worker.py`, `daemon.py` | Unit tested, Host verified (4 worker tests incl. host file hidden and network blocked; daemon two-process failover test; gateway fencing tests) | Live Oracle/laptop worker and optional OpenCode run absent; sandbox requires host user namespaces |
| Dashboard | Direct proxy allowlists, all control screens, tasks create/inspect/approve/deny/cancel/resume/progress, providers, routing, embedding, Google, backup, device, restart persistence, unauthorized rejection; encrypted relay UI/crypto retained | Next.js dashboard, `/api/direct`, `/v1/*` | Browser verified (`direct.spec.ts` passed with real gateway/SQLite/auth fixture); production build passed | Remote Supabase mailbox/Lighthouse suite not run (needs Docker local Supabase or live owner project); live token/device absent |
| Encrypted backup/restore and sync | Sync backup policy covers decisions, conflicts, tasks, events, workers, patches, embedding tables; restore turns running tasks unknown, marks workers offline, clears leases, disables log triggers; background sync health and one-at-a-time guard | `/v1/backup/*`, `/v1/admin/sync`, CLI sync | Unit tested (in-memory remote; `restore_recovers_memory_tasks_and_unknown_work_safely`, `interrupted_duplicate_and_restore`, `backup_policy_covers_every_table`) | Live Supabase project, downtime/reconnection drill and real key rotation absent |
| Local backup, restore and migration | `xcore backup` writes mode-600 approved-personal-data bundle without vault/credentials; `xcore restore` imports into fresh install; `xcore migrate-export/import` preserves messages, facts, decisions, corrections, reminders, schedules, task history, embedding metadata/vectors; neutralizes pending reminders/schedules/jobs and cancels unfinished tasks; validates schema/revision chains and rejects non-empty target | `xcore backup/restore/migrate-*`, `/local/migrate/*`, `migration.rs` | Unit tested (`migration_between_independent_databases_sanitizes_pending_work`), Host verified (three independent temp package installs: migrate + backup/restore retained decisions/facts/task history; pending task cancelled; reminder `migrated`; files mode 600) | Rehearsal on two separate physical hosts and real A10 import not run |
| Security and privacy | Secret masking, sealed credentials, auth scopes, vault canary exclusion, no secrets in exports/migrations, file permissions, route tests | `secrets.rs`, auth `ROUTES`, vault policy, canary | Unit tested, Gateway integrated, Host verified (`scripts/check.sh` canary: no leaks found) | Physical device review pending |
| Linux installer and lifecycle | No-root `scripts/install-linux.sh` for checkout or release package; checks arch/RAM/disk/checksums; first-run hidden key prompt; `xcore install/configure/start/stop/restart/status/chat/diagnose/backup/restore/update/uninstall`; data mode 700, env/backup mode 600; setup live checks for Telegram, dashboard, backup/relay, voice and LAN; readable chat commands | `scripts/install-linux.sh`, `xcore.sh`, `ci/xcore-setup-test.sh` | Host verified (clean extracted package install with temp HOME/XCORE_HOME outside repo, offline self-test, start/chat/backup/migrate/restore/stop; package checksums verified; stubbed setup live checks and chat formatting tests pass; Rust gateway tests not run here because cargo is absent) | `xcore update` from a package requires extracting the next package (documented); source-checkout install branch uses same script logic |
| Release artifacts | `tools/package-linux.sh` builds Linux x86_64 package with binary, xcore/installer, docs, VERSION, Cargo.lock, SBOM, license, manifest, SHA256SUMS; `tools/package.py` rebuilds ARM64/ARMv7 packages with gateway, jarvisd, native engines, scripts, docs, manifests, checksums; workflow uploads workflow artifacts only (never publishes) | `dist/`, `.github/workflows/release-candidates.yml` | Host verified (Linux x86_64 ELF and ARM64/ARMv7 packages built, architecture/library checked with `file`/`readelf`; old checksum list refreshed) | QEMU not installed; workflow not executed on GitHub from this container; physical A10 not available |
| Docs and evidence | New LINUX_OWNER_TESTING, A10_DEPLOYMENT, LINUX_TO_A10_MIGRATION; fixed OWNER_PRETEST_LINUX reveal PIN/task ID steps; updated OPERATIONS/PROGRESS/matrix/checklist; README quick start | `docs/`, README | Host verified | Live/device sections remain owner checklist items |

## Exact checks run in this pass

- `cargo fmt --all`
- `cargo clippy --workspace --all-targets -- -D warnings` (via `scripts/check.sh`)
- `cargo test --workspace` (via `scripts/check.sh`; one ignored Stage 14/whisper etc as reported in final log)
- `bash scripts/check.sh` (fmt, clippy, tests, probe, model integrity, NDK, cargo deny licenses, canary)
- `python3 -m unittest discover -s tools/worker -p 'test_*.py'` (4 passed)
- `python3 -m unittest discover training` (21 passed)
- `cd dashboard && npm run build` (passed)
- `cd dashboard && npx playwright test direct.spec.ts` with local library/font paths (1 passed)
- `bash tools/package-linux.sh`; `bash target/rebuild-package.sh`; `sha256sum -c` package checks
- Clean install + lifecycle + migration + backup/restore rehearsal with three independent temp `XCORE_HOME` installs
- `file`/`readelf` on Linux/ARM package executables; suspicious-file scan for databases/env/keys/GGUF in packages

## Remaining gaps and exact next commands

- Fine-tuned Qwen and local embedding artifacts: install with commands in
  `docs/OPERATIONS.md` ("Final Qwen2.5-0.5B-Instruct fine-tune installation");
  run real inference/embedding smoke and Stage 14 `scripts/exam.sh`.
- Live providers: add key via hidden prompt/dashboard, test routing, failover,
  quota/auth failure and offline-only switching.
- Live Google: authorize a disposable test account, test calendar approval,
  conflict after approval, token refresh/revocation and app reads/writes.
- Live Telegram: pair a disposable bot, test owner-only text/voice/approval and
  duplicate update handling.
- Live Supabase: apply migrations, test encrypted automatic sync, downtime,
  interrupted upload, duplicate snapshot and fresh restore; run
  `dashboard/dashboard.spec.ts`/`verify.sh` with local Supabase or owner project.
- Oracle/OpenCode: enroll a real worker, test lease failover, sandbox limits and
  approved repository scope.
- QEMU/ARM emulator: install `qemu-user` and run package startup checks; not
  available in this container.
- Physical A10: follow `docs/A10_DEPLOYMENT.md` and `docs/device-checklist.md`
  when the device is available.
