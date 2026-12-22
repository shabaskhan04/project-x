# Cortex implementation state

Updated: 2026-12-22, second implementation pass (gateway integration, dashboard,
protocol operations, sync, benchmarks and required docs). Branch
`freebuff/c21b5b1e858ef4dbc3e69af7`; changes are uncommitted. Nothing was
pushed, deployed or published.

See also: [INTEGRATION_REPORT.md](INTEGRATION_REPORT.md),
[BENCHMARK_RESULTS.md](BENCHMARK_RESULTS.md),
[DEPLOYMENT_GUIDE.md](DEPLOYMENT_GUIDE.md),
[REMAINING_LIMITATIONS.md](REMAINING_LIMITATIONS.md).

## Current state

Host-side integration is done and tested:
- Gateway ↔ Cortex bridge over the existing mTLS peer channel with circuit
  breaker, deadlines, capability cache and local fallback.
- Shared `answer_turn` pipeline uses Cortex for deterministic graph/agent
  intents; commands, blocked turns, vault and memory hits stay local.
- Automatic incremental sync from the canonical change feed to Device B, with
  cursor recovery and manual `POST /v1/cortex/sync`.
- Gateway routes and diagnostics for Cortex status, graph, agents, workflows,
  proactive rules and sync.
- Dashboard has five live Cortex pages and API allowlists.
- Two-process E2E test passes using separate gateway and Cortex processes.
- Required docs created; existing Cortex docs updated.

Still open:
- Android NDK build of `cortexd` (NDK missing in this VM), phone install and
  physical-device validation.
- Real local model/embedding adapter on Device B and notification delivery for
  proactive/workflow output through Telegram/Android.
- Global gateway mutex is still held across remote Cortex calls.
- Browser interaction tests did not run (missing system libraries).
- 100,000-record host benchmark status is in BENCHMARK_RESULTS.md.

## Completed stages (host)

- Stage 17 — Repository audit and compatibility baseline.
- Stage 18 (partial) — Typed Cortex operation channel over mTLS cluster
  transport; `cortexd` CLI; gateway integration now added in this pass.
- Stage 19 — SQLite temporal knowledge graph (`jarvis-graph`), including
  multi-valued predicates (`works_on`, `member_of`, `involved_in`) with
  unconfirmed-value conflicts.
- Stage 20 — Incremental memory sync: migration 016 change feed, tombstones,
  idempotent apply, checkpoints, fingerprint, rebuild, vault redaction.
- Stage 21 — Hybrid retrieval and bounded context packets with RRF, privacy
  policy twice, local fallback, vault scan.
- Stage 22 — Universal agent runtime with validated TOML/JSON definitions,
  allowlists, approval, write ledger, budgets, loop protection, schema checks,
  untrusted-output handling.
- Stage 23 — Eight built-in specialized agent definitions and deterministic
  extraction.
- Stage 24 (partial) — Sequential dependency/condition/checkpoint orchestrator
  with retries and aggregation. Cross-device worker-task placement is not
  implemented.
- Stage 25 — Durable typed workflow engine with 9 seeded workflows, wait and
  approval checkpoints, schedule/event/manual triggers, error branches.
- Stage 26 — Opt-in proactive rules with quiet hours, daily limit, dedupe,
  snooze, dismiss, evidence and inferred flags.
- Stage 27 (partial) — Dashboard Cortex pages: overview, knowledge graph,
  agents, workflows (JSON editor), proactive. Drag-and-drop workflow canvas is
  absent.
- Stage 28 (partial) — Resource profiles, 350 MiB reserve, heavy gate, bounded
  buffers, release benchmark binary. Android install script written and syntax
  checked only.

## Modified and new files in the second pass

Modified:
- `crates/jarvis-gateway/src/lib.rs` (Cortex module, routes, `answer_turn`
  integration, status).
- `crates/jarvis-gateway/Cargo.toml` (Cortex, agents, services dependencies).
- `crates/jarvis-cortex/src/protocol.rs` (workflow/proactive/graph sync ops).
- `crates/jarvis-cortex/src/sync.rs` (record-level apply support).
- `crates/jarvis-cortex/src/bin/cortex-bench.rs` (percentile stats, RSS, DB
  sizes, startup/recovery, keyword/semantic/traversal samples).
- `crates/jarvis-graph/src/lib.rs` (multi-valued predicates and inferred-value
  conflict recording).
- `crates/jarvis-services/src/cluster/transport.rs` and `mod.rs` (`CORTEX_OPS`
  additions, `Peer::with_dir`, `daemon_cortex_in`).
- `dashboard/app/dashboard.tsx`, `dashboard/app/api/direct/route.ts`.
- `docs/openapi.json` (regenerated for Cortex routes).
- `Cargo.lock`.

New:
- `crates/jarvis-gateway/src/cortex.rs`
- `crates/jarvis-gateway/tests/cortex_e2e.rs`
- `dashboard/app/cortex.tsx`
- `docs/cortex/INTEGRATION_REPORT.md`
- `docs/cortex/DEPLOYMENT_GUIDE.md`
- `docs/cortex/BENCHMARK_RESULTS.md`
- `docs/cortex/REMAINING_LIMITATIONS.md`

## Database migrations

- `jarvis-storage` migration 016: `cortex_changes` + indexes + triggers; added
  to `DEVICE_LOCAL_TABLES`. `user_version` 16.
- `cortex.db` and `graph.db` schemas created idempotently. `graph.db` still has
  no schema version table.
- Gateway state table `cortex_client` stores the Device B sync cursor.

## Passed tests (this pass)

- `cargo test --workspace --no-fail-fast`: 213 passed, 0 failed, 3 ignored.
- `cargo test -p jarvis-gateway --test cortex_e2e`: 2 passed (two real
  processes, separate DBs, mTLS).
- `cargo fmt --all -- --check`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed.
- `cargo deny check licenses` and `cargo deny check advisories`: passed.
- Dashboard `npx tsc --noEmit` and `npm run build`: passed.
- See [TEST_RESULTS.md](TEST_RESULTS.md) for details and tool status.

## Unverified items

- Physical Galaxy A10 devices, LineageOS/Magisk install, boot service, SELinux,
  real Wi-Fi/Tailscale connectivity and mTLS pairing on phones.
- Real live cloud provider call through `HostCloudModel`; local model inference
  and embedding generation on Device B.
- Proactive/workflow notification delivery.
- Dashboard visual rendering and browser interaction (Chromium system
  libraries missing here).
- Android cross-compile (NDK missing here).

## Next exact implementation action

Install the Android NDK, verify `cargo ndk ... build --release -p jarvis-cortex
--bin cortexd`, install on Device B with `scripts/cortex-android-install.sh`,
pair with Device A and run [HARDWARE_CHECKLIST.md](HARDWARE_CHECKLIST.md).
Then wire proactive/workflow notifications into the existing Telegram outbox
and Android notification path, and split Cortex remote calls out of the global
gateway mutex.
