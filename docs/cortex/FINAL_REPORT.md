# Project X Cortex final report

Date: 2026-12-22. Branch: `freebuff/c21b5b1e858ef4dbc3e69af7`.
Nothing was committed, pushed, deployed or published.

## Exact implementation status

Implemented and tested on the host:

- XGraph temporal knowledge graph (`crates/jarvis-graph`), SQLite-only.
- Universal agent runtime, permissions, write ledger, budgets, orchestrator and
  8 built-in specialized agent definitions (`crates/jarvis-agents`).
- Cortex runtime (`crates/jarvis-cortex`): incremental sync, hybrid context
  packets, durable typed workflow engine with 9 example workflows, proactive
  rules, resource profiles and gates, typed protocol dispatch/client, `cortexd`
  CLI and `cortex-bench`.
- Canonical change feed migration 016 and vault redaction in `jarvis-storage`.
- Typed Cortex operations over the existing Stage 11 mTLS cluster transport in
  `jarvis-services`.
- 18 acceptance tests mapped and passing, plus graph, agent and storage tests.
- Host docs: architecture, decisions, test results, hardware budget,
  troubleshooting, upgrade/rollback, hardware checklist, this report.
- Scripts/examples: `scripts/cortex-android-install.sh`,
  `scripts/cortex-bench.sh`, `ci/cortex.sh`, `deploy/cortex/*.example`.

Partial or not implemented (explicitly not complete):

- **Gateway chat/voice/Telegram integration**: not wired. `jarvis-gateway` has
  no Cortex route or automatic remote context expansion yet. Device A is
  unchanged and therefore still works when Device B is off, but it does not use
  Cortex over the network.
- **Dashboard extensions**: none of the 18 requested dashboard views or the
  graph visualization were added. The Next.js app is unchanged.
- **Real model adapter**: `CortexHost` (agent model, embedding, host tools,
  notifications) is an interface. `cortexd`'s default host has no model, so
  `agent.execute`, `embedding.generate` and model steps return clear errors.
- **Distributed orchestration inside existing worker tasks/leases**: not done.
  Orchestration exists in-process with dependency/condition/checkpoint logic.
- **Android packaging/build/startup for Cortex mode**: installer script written
  and syntax-checked only. No aarch64/armv7 build was run. `xcore start
  --mode cortex` was not added to `xcore.sh`.
- **Real hardware benchmarks and 24 h soak**: not run.
- **Benchmark sizes 50k/100k**: not run (only 1k and 5k host runs).

## Features implemented (with evidence)

| Feature | Evidence |
|---|---|
| Persistent knowledge across restart | cortex test 1 |
| Temporal correction, history, time-filtered view | cortex test 2 + graph tests |
| Decision memory and honest missing reason | cortex test 3/4 |
| Bounded multi-hop graph with evidence | cortex test 5 + graph test |
| Local fallback when Device B off | cortex test 6 (`ContextPacket::local_only`) |
| Incremental idempotent reconnect sync, rebuild | cortex test 7 + sync tests |
| Deletion tombstones through graph and retrieval | cortex test 13 + storage feed test |
| Stale graph cannot override canonical correction | cortex test 18 |
| Hybrid retrieval with RRF and token/character budget | cortex test 1/13/15 + context tests |
| Privacy policy and vault canary isolation | cortex test 11/15 + storage feed test |
| Agent allowlists, approval, uncertain-write ledger, loop/budget limits | agents tests + cortex test 10/12/16/17 |
| Prompt injection treated as data | agents test + cortex test 10 |
| Durable workflows: wait, approval, error branch, resume | cortex test 9/16 + workflow tests |
| Proactive opt-in, quiet hours, dedupe, snooze/dismiss | proactive test |
| Resource profiles, 350 MiB reserve, single heavy slot, bounded batches | resources test + cortex test 14 |
| Typed cluster protocol with allowlist, replay cache, stale rejection | cortex tests 8/11/14/19 + services tests |
| Proactive deterministic monitoring | proactive test |

## Features still missing

Gateway/Dashboard integration, real model/tool adapter, worker-task
orchestration, Android builds and startup, real-device validation.

## Actual measured benchmarks (host only)

Host: Linux x86_64, Rust 1.100.1, debug binaries, `MemAvailable` 4,129,784 kB.
Script: `scripts/cortex-bench.sh` (same binary debug). Synthetic data, 500
repeated subject/key pairs (so 500 live facts).

| Records | Live entities / relationships | Canonical insert | Sync | Search | Traversal | Context packet | Health dispatch | Peak RSS |
|---|---|---|---|---|---|---|---|---|
| 1,000 | 500 / 1,000 | 1.04 s | 2.00 s | 0.63 ms | 0.59 ms | 2.62 ms | 3.54 ms | 14.1 MiB |
| 5,000 | 500 / 5,000 | 9.47 s | 11.33 s | 1.14 ms | 1.21 ms | 6.18 ms | 4.13 ms | 17.6 MiB |

Idle `cortex-bench` RSS: 11.3 MiB. These are not Galaxy A10 numbers. Cold/warm
model startup and inference, battery and thermal measurements do not exist
because no model adapter was wired.

## Host test results

- `cargo test --workspace --no-fail-fast`: **211 passed, 0 failed**, exit 0.
- New suites: jarvis-graph 7/7, jarvis-agents 7/7, jarvis-cortex 19/19,
  jarvis-storage 47 passed (includes new feed test, 1 ignored existing
  benchmark), all existing suites still pass.
- `cargo fmt --all -- --check`: exit 0.
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0.
- `cortexd agents` and `cortexd health` smoke commands: returned expected JSON.
- Not run: `cargo deny`, `cargo audit`, full `scripts/check.sh`, Kotlin/Android
  builds, Emulator tests for Cortex.

## Android build results

None. No Android target build of the new crates was attempted. This is a real
gap, not a pass.

## Real hardware tests still required

See [HARDWARE_CHECKLIST.md](HARDWARE_CHECKLIST.md). Also: complete the gateway
wiring first, then run the checklist on both Galaxy A10 phones.

## Remaining risks

- Gateway chat does not yet call Cortex; Cortex is currently reachable only via
  `cortexd` CLI/protocol/tests. The requested end-user experience is not
  complete.
- No real model adapter means agent execution with an actual LLM is untested.
- No dashboard visibility into Cortex or graph.
- Android cross-compile, SELinux, Magisk boot survival and battery behavior are
  unverified.
- Deterministic extraction has low recall; complex memories need an approved
  model step that does not exist yet in `cortexd`.
- `graph.db` has no schema version table yet; future schema changes must add
  one.
- Bounded host benchmark does not exercise 50k/100k scale.

## Commands

Host check:

```sh
. "$HOME/.cargo/env"
ci/cortex.sh
cargo test --workspace --no-fail-fast
scripts/cortex-bench.sh --records 1000 --records 5000
```

Sync test between two host directories (primary store then Cortex files):

```sh
cortexd sync --db /tmp/c/cortex.db --graph /tmp/c/graph.db --main /path/to/jarvis.db
cortexd sync --db /tmp/c/cortex.db --graph /tmp/c/graph.db --main /path/to/jarvis.db --rebuild
```

Query and graph verification on the Cortex side:

```sh
cortexd query --db /tmp/c/cortex.db --graph /tmp/c/graph.db --main /tmp/c/main.db \
  --provider local "what city do I live in"
cortexd health --db /tmp/c/cortex.db --graph /tmp/c/graph.db
cortexd agents
cortexd workflows --db /tmp/c/cortex.db --graph /tmp/c/graph.db
cortexd workflow tick --db /tmp/c/cortex.db --graph /tmp/c/graph.db --main /tmp/c/main.db
cortexd proactive --db /tmp/c/cortex.db --graph /tmp/c/graph.db --main /tmp/c/main.db --enable --tick
```

Device B install and pairing (not yet run on a phone):

```sh
su -c 'CORTEX_BIN=/data/local/tmp/cortexd sh scripts/cortex-android-install.sh'
cortexd nodes pair <primary-private-ip>:9844
cortexd nodes test <cortex-private-ip>:9844
cortexd extension --db /data/adb/jarvis-cortex/state/cortex.db \
  --graph /data/adb/jarvis-cortex/state/graph.db \
  --main /data/adb/jarvis-cortex/state/main.db 0.0.0.0:9844
```

## Deliverable checklist

- [x] Rust code for graph, agents, Cortex, feed, protocol
- [x] Acceptance tests 1–18 on host
- [x] Benchmark binary and host run (1k, 5k)
- [x] Architecture, decisions, test results, hardware budget, state, report
- [x] Troubleshooting, upgrade/rollback, hardware checklist
- [x] Device config examples and install/bench scripts
- [ ] Gateway chat integration
- [ ] Dashboard extensions
- [ ] Real model/tool host adapter
- [ ] Android build and phone validation
