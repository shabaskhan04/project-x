# Cortex implementation state

Updated: 2026-12-22 (single session; stages 17–30 requested, implemented as a
coherent subset with explicit gaps below).

## Current stage

Stage 23–25 core work complete on host (specialized agent definitions,
multi-agent orchestration primitives, durable workflow engine) plus Stage 17–22
foundations and Stage 26 proactive rules and Stage 28 resource profiles.
Remaining Stages 27 (dashboard), 29/30 phone validation, and gateway chat
wiring are open.

## Completed stages (host)

- Stage 17 — Repository audit and compatibility baseline (actual source read;
  baseline tests 22 suites green; docs created).
- Stage 18 (partial) — Typed Cortex operation channel over the existing mTLS
  cluster transport; `cortexd` CLI with start/pair/probe/remove equivalents;
  Android install script written (not phone-tested). Gateway chat pipeline not
  wired.
- Stage 19 — SQLite temporal knowledge graph (`jarvis-graph`) with schema,
  entity resolution, aliases, temporal correction, contradictions, bounded
  traversal, pruning, rebuild, search.
- Stage 20 — Incremental memory sync: storage migration 016 change feed,
  tombstones, idempotent apply, checkpoints, fingerprint, rebuild, vault
  redaction.
- Stage 21 — Hybrid retrieval and bounded context packets with RRF, privacy
  policy twice, local fallback, vault scan.
- Stage 22 — Universal agent runtime with validated TOML/JSON definitions,
  allowlists, approval, write ledger, budgets, loop protection, schema checks,
  untrusted-output handling.
- Stage 23 — Eight built-in specialized agent definitions and deterministic
  extraction.
- Stage 24 (partial) — Dependency/condition/checkpoint orchestrator with
  retries and aggregation. Durable orchestration checkpoints inside `cortex.db`
  and cross-device task placement are not implemented; existing worker
  leases/tasks untouched.
- Stage 25 — Durable typed workflow engine with 9 seeded example workflows,
  wait/approval checkpoints, schedule/event/manual triggers, error branches.
- Stage 26 — Opt-in proactive rule evaluation with quiet hours, daily limit,
  dedupe, snooze, dismiss, evidence and inferred flags.
- Stage 28 (partial) — Resource profiles, 350 MiB reserve, heavy gate, bounded
  buffers, host benchmark binary, Android install script.

## Not completed (do not treat as done)

- Gateway chat/voice/Telegram integration calling Cortex over the peer channel
  and falling back automatically (host traits exist; `jarvis-gateway` routes
  unchanged).
- Dashboard extensions listed in the request (all 18 UI items); Next.js app is
  unchanged.
- Real model adapter for `CortexHost::run_agent` / `embed` (existing provider
  manager and llama.cpp are not wired into `cortexd`).
- Durable orchestration checkpoint store on `cortex.db` and distributed task
  queue behaviour with existing worker fencing.
- Android aarch64/armv7 builds of the new crates, real A10 measurements,
  24-hour soak, thermal/battery data.
- Benchmark records 50,000 and 100,000.
- `cargo deny` / `cargo audit` / full `scripts/check.sh` (tools unavailable).

## Modified files

- `Cargo.toml` (workspace members), `Cargo.lock` (new crates/deps resolved).
- `crates/jarvis-storage/src/lib.rs` (migration 16, module export).
- `crates/jarvis-storage/src/sync.rs` (`cortex_changes` device-local policy).
- `crates/jarvis-storage/src/tests.rs` (user_version 15→16).
- `crates/jarvis-services/src/cluster/transport.rs` (`Op::Cortex`, ops list,
  client, `daemon_cortex`, `CortexHandler`).
- `crates/jarvis-services/src/cluster/mod.rs` (exports).
- `crates/jarvis-graph/src/lib.rs` (added superseded-source helpers, history
  edges, events, activity, type aliases; later additions from this session).
- Docs: `docs/cortex/*`, `docs/PROGRESS.md`, `docs/device-checklist.md`,
  `docs/QUESTIONS.md`.

## New files

- `crates/jarvis-graph/{Cargo.toml,src/lib.rs,src/tests.rs}`
- `crates/jarvis-agents/{Cargo.toml,src/lib.rs,src/tests.rs,agents/*.toml (8)}`
- `crates/jarvis-cortex/{Cargo.toml,src/lib.rs,src/main.rs,src/sync.rs,src/context.rs,src/workflows.rs,src/workflows/*.toml (9),src/proactive.rs,src/resources.rs,src/protocol.rs,src/tests.rs,src/bin/cortex-bench.rs}`
- `crates/jarvis-storage/src/016.sql`, `crates/jarvis-storage/src/cortex.rs`
- `scripts/cortex-android-install.sh`, `scripts/cortex-bench.sh`, `ci/cortex.sh`
- `deploy/cortex/primary.env.example`, `deploy/cortex/cortex.env.example`
- `docs/cortex/{ARCHITECTURE,DECISIONS,HARDWARE_BUDGET,TEST_RESULTS,IMPLEMENTATION_STATE,TROUBLESHOOTING,UPGRADE_ROLLBACK,HARDWARE_CHECKLIST,FINAL_REPORT}.md`

## Database migrations

- `jarvis-storage` migration 016 (`016.sql`): `cortex_changes` table + indexes
  + triggers on `facts`, `decisions`, `chunks`; `user_version` 16. Applies
  forward from 0 and from 15. `cortex_changes` added to `DEVICE_LOCAL_TABLES`.
- `cortex.db` schema created idempotently in `CortexDb::open`.
- `graph.db` schema created idempotently in `Graph::open` (no version table yet;
  additive `create ... if not exists`).

## Architecture decisions

See [DECISIONS.md](DECISIONS.md) (12 recorded decisions).

## Passed tests

Full workspace: 211 passed, 0 failed (`cargo test --workspace --no-fail-fast`).
New: graph 7, agents 7, cortex 19, storage change-feed 1. Clippy `-D warnings`
and `cargo fmt --check` pass. Details in [TEST_RESULTS.md](TEST_RESULTS.md).

## Failed tests

None remaining. During development, two storage tests expected schema version
15; updated to 16 for the new migration.

## Unverified items

- Physical Galaxy A10 (both devices), LineageOS/Magisk install, boot service,
  SELinux, real Wi-Fi/Tailscale/Tailscale-off connectivity, mTLS pairing on
  phones.
- Real model inference, provider routing, embeddings and agent tool execution
  through the gateway host.
- Supabase backup/restore of the new device-local feed semantics (no new
  authoritative table was added, so existing backup is unchanged).
- Browser/dashboard behavior.

## Known limitations

- `graph.db` schema upgrades rely on additive `if not exists`; no migration
  version is stored for graph yet.
- Deterministic extraction covers a small set of first-person patterns only;
  complex statements are skipped rather than guessed.
- Workflow scheduler uses UTC and one interval/daily-hour per workflow.
- Sequential orchestration only; parallel execution is not enabled yet.
- Agent runs and workflow notifications are not delivered to Telegram/voice;
  the host callback must do that.
- Rebuild restores current live decisions and live facts history; superseded
  decision rows are not replayed as history.
- `cortexd extension` default host has no model/embedding provider; ops that
  need them return clear errors.

## Next exact implementation action

Wire `jarvis-gateway` to the Cortex peer client: add a `CortexClient` wrapper
around `jarvis_services::cluster::Peer` + `protocol::call_peer`, use it for
optional graph expansion in the existing context packet path with local
fallback, and expose read-only status routes (`/v1/cortex/*`) with existing
owner auth. Then add the dashboard views (Cortex overview, devices, agents,
workflows, knowledge graph) using bounded gateway endpoints. After that, build
`cortexd` for `aarch64-linux-android`/`armv7-linux-androideabi`, run the
hardware checklist, and record real benchmarks.
