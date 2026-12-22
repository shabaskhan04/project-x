# Cortex test results

All results below were observed on the development host (Linux x86_64, Rust
1.100.1) on 2026-12-22. No Galaxy A10, Android build, emulator, live model,
live provider, live Telegram or live Supabase call was run.

## Baseline (before changes)

`cargo test --workspace --no-fail-fast` on the unchanged tree:
22 test suites passed, 0 failures. Baseline `scripts/check.sh` was not re-run
before edits because cargo was not initially installed; the workspace tests
were recorded as the baseline.

## Added and run tests

| Suite | Result |
|---|---|
| `jarvis-graph` | 7 passed, 0 failed |
| `jarvis-agents` | 7 passed, 0 failed |
| `jarvis-cortex` (lib, including acceptance tests 1–18 mapped below) | 19 passed, 0 failed |
| `jarvis-cortex` `resources` unit test | included in the crate tests |
| `jarvis-storage` (includes new change-feed test and preserved backup policy test) | 47 passed, 0 failed, 1 ignored (existing release benchmark) |
| `jarvis-services` (cluster transport with new typed Cortex op) | passed (existing suites) |
| Full workspace | **211 passed, 0 failed** across 30 test targets (`cargo test --workspace --no-fail-fast`, exit 0) |

Quality gates observed on host:

- `cargo fmt --all -- --check` -> exit 0
- `cargo clippy --workspace --all-targets -- -D warnings` -> exit 0
- `cargo build -p jarvis-cortex --bins` -> ok
- `cortexd agents` and `cortexd health --db ... --graph ...` -> returned
  expected JSON with 8 agents and default budgets (350 MiB reserve, depth 2,
  heavy concurrency 1, 9 seeded workflows).
- `scripts/cortex-android-install.sh`: syntax checked only (`bash -n`); not
  run on a phone.
- `cargo deny check licenses` and `cargo audit` were not run (binaries not
  installed in this environment). Full `scripts/check.sh` therefore was not
  executed end to end.

## Acceptance test mapping

| Test | Where covered | What was verified |
|---|---|---|
| 1 Persistent personal knowledge | `jarvis-cortex` `test01_...` | fact saved, synced, all databases closed and reopened, retrieved in hybrid packet with canonical source id evidence |
| 2 Temporal correction | `test02_...` | live value is corrected value; history keeps old value with superseding id; conflict closed; time-filtered view returns old value before correction |
| 3 Decision memory | `test03_test04_...` | choice, reason and `decisions:` source id retrieved |
| 4 Missing evidence | same test | decision without reason returns `reason: null`, `reason_known: false`; packet contains "will not invent" note |
| 5 Multi-hop knowledge | `test05_...` | 2-hop path person→project→client, depth 1 returns none, evidence and source ids on edges, depth clamp |
| 6 Device B unavailable | `test06_test07_...` | `ContextPacket::local_only` returns corrected canonical fact without graph |
| 7 Reconnection | same test | incremental sync applies only new changes; second sync applies 0; live graph has one corrected value; rebuild matches live counts |
| 8 Multi-agent task | `jarvis-agents` orchestrator test + `test08_...` | dependency order, isolated subtasks, skip condition, checkpoints/resume, partial failure, protocol execution and status record, idempotent replay |
| 9 Interrupted workflow | `test09_...` | wait step persisted, run forced to `running` then resumed after expiry, notify ran once, completed run not repeated |
| 10 Unauthorized tool | `jarvis-agents` tests + `test10_...` | unknown/shell op rejected, disallowed tool rejected before execution, workflow script step rejected, vault tool in agent spec rejected |
| 11 Secret isolation | `test11_...` + storage feed test | vault canary absent from graph, packets, embedding requests, protocol responses and operation log; canary feed record replaced by tombstone |
| 12 Prompt injection | `jarvis-agents` prompt-injection test + `test10_...` | tool output labelled untrusted; injected `notes.write`/tool calls refused before execution; injection text extracted only as plain memory proposal |
| 13 Memory deletion | `test13_...` | canonical delete emits tombstone; synced graph edges removed; change log records deletion; local retrieval no longer returns chunk |
| 14 Resource pressure | `resources` test + `test14_...` | LOW_MEMORY/EMERGENCY profiles, heavy refused, background sync returns None, heavy gate admits one; protocol returns `busy` when refused (host benchmark gate) |
| 15 Provider failure | `test15_...` + agents ledger test | failing embedder still produces lexical packet; failing host embed reports `unavailable`; cloud packet excludes private canonical records without authorization and includes them with explicit authorization |
| 16 Duplicate external writes | agents ledger test + `test16_...` | uncertain external write refused; completed workflow step not repeated on resume; unapproved MCP tool refused by host allowlist |
| 17 Agent runaway | agents tests + `test10_...` | repeated identical call stopped, max steps, token budget, cancellation, delegation depth, >32 workflow steps rejected |
| 18 Stale graph protection | `test18_...` | disconnected correction shown locally; after reconnect stale graph value superseded; packet contains Pune and not Delhi as a confirmed fact |

## Host benchmark (synthetic data, debug build)

Command: `./target/debug/cortex-bench --records 1000 --records 5000`
(equivalent script: `scripts/cortex-bench.sh`). Host `MemAvailable` was
4,129,784 kB; idle RSS 11,548 kB. These are **host** measurements, not phone
measurements, and the debug build is slower than a release build.

| Records inserted | Live graph facts/relationships | Canonical insert (s) | Sync (s) | Graph search (ms) | Traversal (ms) | Context packet (ms) | Health dispatch (ms) | Peak RSS after run (kB) |
|---|---|---|---|---|---|---|---|---|
| 1,000 | 500 entities / 1,000 relationships | 1.04 | 2.00 | 0.63 | 0.59 | 2.62 | 3.54 | 14,420 |
| 5,000 | 500 entities / 5,000 relationships | 9.47 | 11.33 | 1.14 | 1.21 | 6.18 | 4.13 | 17,992 |

Note: the generator reuses 500 subject/key pairs, so later facts supersede
earlier ones; the graph holds the 500 live facts and all recorded history
edges. 50,000 and 100,000 record runs were not executed in this session.
Context packet returned 0 items for the synthetic query "value 42" because the
existing retriever did not match that synthetic text; latency is still real.

## Pre-existing failures

None after fixes. Two storage tests asserted `user_version == 15`; they were
updated to 16 to match the new migration. No existing test was skipped or
weakened.
