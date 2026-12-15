# Requirement-to-implementation matrix (2026-12-15, release-candidate checkpoint)

Evidence levels: Planned, Implemented, Unit tested, Gateway integrated,
Fixture verified, Host verified, Browser verified, Live-provider verified,
ARM build verified, QEMU verified, Real-A10 verified, Release ready.

"No live provider, Google, Telegram, Supabase, Oracle or Galaxy A10 result
exists in this session. Host and browser checks used temporary local fixtures
and fake loopback services only. Every unverified level is listed as a blocker."

| Requirement | Implementation | Entry point | Verification level | Remaining blocker |
| --- | --- | --- | --- | --- |
| Unified request lifecycle (CLI, voice, Telegram, dashboard, jobs) | Brain + durable `tasks`; voice calls `task_talk_confirmed`; dashboard chat uses `/v1/chat` | `POST /v1/chat`, `POST /v1/tasks`, Telegram, voice | Gateway integrated, Fixture verified, Browser verified (dashboard chat creates and keeps task) | One consolidated 17-step cross-channel test not written; live Telegram token absent |
| BYOK providers | `providers.rs`; provider keys sealed at rest with XChaCha20-Poly1305 (`secrets.rs`, `gateway.key`, mode 0600); legacy plaintext migrates in place; keys never returned | `GET/POST/DELETE /v1/providers`, `/v1/providers/test`, `/v1/providers/enable`, CLI `jarvis providers` | Unit tested, Gateway integrated, Browser verified (add provider, key stored sealed) | Live provider API key absent; provider test probe not run live |
| Ordered routing and fallback | `choose_chain`, `resolve`, role syntax `provider:model`, `Fallback` provider rotates on Rate/Invalid/Budget; manual never falls back; offline-only never uses cloud; sensitive data stays local | `GET /v1/routing`, `POST /v1/routing`, `POST /v1/route`, CLI `routing` | Unit tested, Gateway integrated, Browser verified (routing page) | Live multi-provider failover not run |
| Qwen2.5-0.5B local model | `LocalModel` HTTP runtime with grammar, timeouts, memory check, one process slot; GGUF checksum registration | `GET/POST/DELETE /v1/models`, enable/test, CLI `models` | Unit tested with fake endpoint, Browser verified (local models page renders) | Fine-tuned GGUF artifact absent; real inference not run |
| Stage 14 training/eval | Existing pipeline preserved | Not a runtime route | Implemented (unchanged) | Dataset/artifact and GPU training not run |
| Canonical memory / context packet | SQLite facts, decisions, history, chunks; `context::packet` uses real embedder | `/v1/context/packet`, memory routes | Gateway integrated, Unit tested | Live embedding quality not benchmarked |
| Versioned embedding indexes | Migrations 012/013; independent `embedding_indexes` and `embedding_vectors`; cursor incremental indexing, content hash, deletion propagation, rebuild, stale marking; chat-model change does not touch indexes | `GET/POST /v1/indexing`, `GET/PUT /v1/embedding`, CLI `indexing`, background thread in `serve` | Unit tested (`incremental_index_rebuild_and_deletion_propagation`, `model_mismatch_marks_stale_without_writing`), Browser verified (create index) | Embedding model download and live embedding call absent |
| Shared Google OAuth accounts | `accounts.rs`: PKCE S256, single-use state, offline refresh, rotation lock, scope checks, revoke detection, multi-account; tokens sealed at rest | `/v1/google/accounts|authorize|complete|disconnect`, CLI `google` | Unit tested, Gateway integrated, Browser verified (accounts page) | Owner Google OAuth client and live consent absent |
| Google application adapters | `google.rs`: Calendar, Gmail, Drive, Docs, Sheets, Tasks, Contacts, Slides with minimum scopes; calendar duplicate check by `jarvisTaskId`; writes create approval-bound `google` task and read back before `done` | `POST /v1/google/call`, CLI `google call|write`, `task add google` | Unit tested (`calendar_create_deduplicates_and_reads_back`, minimum scopes, bad action refused), Gateway integrated (`google_write_waits_for_approval_and_reads_back`) | Live Google account and disposable test calendar absent |
| Calendar find-free-hour workflow | `find_free` merges busy intervals, creates approval-bound absolute child; relative dates resolve at creation; read-back verifies id/title/start/end/zone | `POST /v1/tasks` (`find_free|create|update|cancel|availability`), CLI `task add free` | Gateway integrated, Fixture verified | Live Google Calendar adapter call not run |
| Durable tasks and scheduling | Existing states, retries, leases, fences, outbox, dedupe, cancellation | `/v1/tasks/*`, CLI `tasks` | Gateway integrated, Fixture verified, Browser verified (task survives gateway restart), Host verified (`offline_acceptance_scenario_survives_restart_and_recovers`: 14-step offline scenario) | Physical A10 delivery checks pending |
| Voice / Telegram / Android | Voice persists task before brain; text fallback and local confirmation kept; paired owner receives asynchronous worker task results through the Telegram outbox | `/v1/voice/*`, Telegram webhook/polling, `telegram::step` | Fixture verified (owner pairing, result delivery, duplicate update ignored, offline reminder) | Real STT/TTS engine, Telegram token, physical A10 |
| Worker fencing and daemon | Migration 014 adds attempt IDs, monotonic fences; stale worker cannot complete reassigned task; `worker_renew|progress|cancel|release|complete_fenced`; `tools/worker/daemon.py` enrolls/registers/leases/renews/progress/cancels and runs child with memory/CPU/process/file limits | `/v1/workers/*`, `tools/worker/daemon.py` | Unit tested (`worker_renew_progress_cancel_and_fencing`), Host verified (two-process daemon failover test passed) | Live Oracle/laptop worker and real repository task not run |
| Encrypted Supabase backup/restore and automatic sync | Backup table policy includes decisions, conflicts, tasks, events, workers, patches and embedding tables; restore safety; `sync_status` health rows; background sync thread with one-at-a-time guard | `/v1/backup/*`, `GET /v1/backup/status`, `POST /v1/admin/sync`, CLI backup/sync | Unit tested (in-memory remote), Browser verified (backup status page) | Supabase project/keys and live restore drill absent |
| Dashboard | Next.js screens for Overview, Chat, Tasks, Approvals, Progress, Memory, Decisions, Reminders, Providers, Routing, Local models, Embeddings, Google, MCP, Telegram, Voice, Workers, Patches, Backup, Device, Privacy, Vault; direct proxy allowlists; direct mode opens without a device report when no report exists | `/v1/*` via `/api/direct` | Browser verified (`dashboard/direct.spec.ts`: real gateway, SQLite, tasks create/inspect/approve/deny/cancel/resume/progress, memory correction/provenance, local model lifecycle, Google consent, embedding index, worker fenced completion and patch rejection, backup/device status, restart persistence, unauthorized rejection) | Remote Supabase report transport and Lighthouse not re-run this session |
| Proactive morning brief | Existing opt-in brief, dedupe, pause/resume | `/v1/brief`, CLI `brief` | Fixture verified | Live sources absent |
| Security and privacy | Secret type masked and non-serializable; credentials sealed at rest; OAuth tokens never listed; new routes admin-scoped; vault policy keeps vault values out of cloud prompts | Auth scope table `ROUTES`, `secrets.rs`, canary | Unit tested, Gateway integrated, Host verified (`scripts/check.sh` canary: no leaks found); route tests cover provider, Google, indexing, settings, backup status and worker canary paths | Physical device review pending |
| A10 resource optimization | Bounded bodies, limits, local model memory check/unload, one child slot, worker resource limits; 2 GB target | Runtime | Implemented | On-device measurements absent; physical A10 unavailable until 2027-01-09 |
| Onboarding and installer | Existing `xcore.sh` and release scripts | — | Implemented (unchanged) | Not re-verified this session |
| ARM64/ARMv7 release artifacts | `tools/package.py`, `tools/build-engines.sh`, NDK r26d, Rust targets installed | `target/aarch64-linux-android/release/jarvis`, `target/armv7-linux-androideabi/release/jarvis`, `dist/jarvis-0.1.0-aarch64.tar.zst`, `dist/jarvis-0.1.0-armv7.tar.zst` | ARM build verified, packaged, checksummed | QEMU not installed in this container; no emulator run; physical A10 still pending |
| Docs and evidence | This matrix, PROGRESS, device checklist, master checklist, provider and security docs | — | Host verified (commands recorded) | Owner credential checks and device checks remain |

## Exact commands checked in this checkpoint

- `export PATH="$HOME/.cargo/bin:$PATH"; cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets --locked -- -D warnings`
- `cargo test -p jarvis-gateway --lib offline_acceptance_scenario -- --nocapture`
- `cargo test --workspace --locked`
- `bash scripts/check.sh` (fmt, clippy, tests, probe, model integrity, NDK, cargo deny licenses, canary secret)
- `cargo run -q -p jarvis-gateway --bin jarvis -- openapi > docs/openapi.json`
- `cd dashboard && npm ci && npm run build`
- `cd dashboard && npx playwright test direct.spec.ts` (requires Chromium; local font and library paths were supplied in this container)
- `python3 -m unittest tools/worker/test_daemon.py`

## Exact next commands for unfinished checkpoints

- Live provider: `jarvis providers add groq groq llama-3.1-8b-instant --key-stdin` (key supplied privately); `jarvis providers test groq`.
- Live Google: `jarvis google authorize CLIENT_ID http://127.0.0.1:8766/callback "openid email https://www.googleapis.com/auth/calendar"`; then `jarvis google call calendar.list '{"account_id":1}'`.
- Local model: `jarvis models add qwen /path/model.gguf --endpoint http://127.0.0.1:8080/v1/chat/completions`; `jarvis models test qwen`.
- Supabase sync: set `SUPABASE_URL`, `SUPABASE_SERVICE_KEY` (or project keys), then `POST /v1/admin/sync`.
- ARM builds: NDK r26d and both Rust Android targets are installed and verified. Archives `dist/jarvis-0.1.0-aarch64.tar.zst` and `dist/jarvis-0.1.0-armv7.tar.zst` exist with the checksums above. QEMU is not installed in this container; install `qemu-user` to run emulator checks.
- Physical A10: run `docs/device-checklist.md` after 2027-01-09.
