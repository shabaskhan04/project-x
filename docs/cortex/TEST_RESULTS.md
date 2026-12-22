# Cortex test results

All results below were observed on the development host (Linux x86_64, Rust
1.100.1) on 2026-12-22 in the second implementation pass. No Galaxy A10,
Android build, emulator, live model, live provider, live Telegram or live
Supabase call was run.

## Commands and results

| Command | Result |
|---|---|
| `cargo test --workspace --no-fail-fast` | **213 passed, 0 failed, 3 ignored** (exit 0) |
| `cargo test -p jarvis-gateway --test cortex_e2e` | **2 passed** in the workspace run (about 7 s; includes the child-process test entry) |
| `cargo fmt --all -- --check` | passed (exit 0) |
| `cargo clippy --workspace --all-targets -- -D warnings` | passed (exit 0) |
| `cargo deny check licenses` | `licenses ok` (exit 0) |
| `cargo deny check advisories` | `advisories ok` (exit 0) |
| `cargo audit` | not completed; tool build was still running in this VM (see below) |
| Dashboard `npx tsc --noEmit` | passed (exit 0) |
| Dashboard `npm run build` | passed (Next.js routes built) |
| Dashboard `npx playwright test direct.spec.ts` | **failed to launch browser**: Chromium downloaded, but host lacks `libglib-2.0.so.0`; no browser test ran |
| `scripts/cortex-android-install.sh` | `bash -n` syntax only; not run |
| Android cross-compile | blocked: no NDK and no `aarch64-linux-android-clang` |
| `docs/openapi.json` | regenerated from gateway binary (exit 0) |
| `scripts/check.sh` end to end | not run as one command; the individual steps above were run |

`cargo-deny` was installed in this pass. `cargo-audit` was still compiling when
this report was written, so no audit result is claimed. Full
`scripts/check.sh` also runs probe/setup-all/model scripts; those were not run
again in this pass because no related files changed.

## Suite breakdown (workspace run)

| Suite / target | Passed | Notes |
|---|---|---|
| jarvis-graph | 7 | includes multi-valued predicate conflict fix |
| jarvis-agents | 7 | existing agent runtime and built-in definitions |
| jarvis-brain | 17 | existing |
| jarvis-cortex | 19 | includes acceptance tests 1–18 |
| jarvis-storage | 47 passed, 1 ignored | includes change feed and backup policy |
| jarvis-gateway | 82 passed, 1 ignored | existing gateway tests |
| jarvis-gateway `cortex_e2e` | 2 | two-process Device A + Device B test and child entry |
| jarvis-services, jarvis-core, jarvis-android, jarvis-voice and others | passed | no failures |
| Total | **213 passed** | 0 failed, 3 ignored existing tests |

During this pass one graph test, `inference_never_replaces_confirmed_fact`,
failed after multi-valued predicates were added. The code was fixed so an
inferred extra value records an `unconfirmed_conflict` while the confirmed fact
stays live; the test passes unchanged.

## Two-process end-to-end test coverage

`crates/jarvis-gateway/tests/cortex_e2e.rs` runs a real gateway (Device A) and
a separate child process running `daemon_cortex_in` (Device B), each with its
own databases and OpenSSL-generated mTLS identity files. It tests:

1. Pairing and mutual authentication between the two processes.
2. Gateway request reaching Cortex through the peer channel.
3. Canonical memory sync and graph creation from real canonical writes.
4. Graph retrieval and relationship answer through the normal chat pipeline.
5. Agent execution through a normal assistant request with an honest failure
   when no model is configured.
6. Device B stopped: local chat fallback still works.
7. Device B restarted: reconnection and incremental sync resume.
8. Secret isolation: a vault canary saved through local `PUT /v1/vault/item`
   gets 403 on graph query and is absent from the graph database.

Requirement items not covered by this test (workflow process-death recovery,
memory correction/deletion propagation over two processes, unauthorized agent
operations via chat, provider failures, memory pressure and dashboard API
integration) remain covered by the existing single-process Cortex tests listed
below; a two-process test was not written for each of them.

## Acceptance test mapping (existing tests preserved)

| Test | Where covered | What was verified |
|---|---|---|
| 1 Persistent personal knowledge | `jarvis-cortex` `test01_...` | fact saved, synced, databases reopened, retrieved with source evidence |
| 2 Temporal correction | `test02_...` | corrected value live, old value in history and time-filtered view |
| 3 Decision memory | `test03_test04_...` | choice, reason and `decisions:` source id retrieved |
| 4 Missing evidence | same test | no reason returns `reason: null`, `reason_known: false`, no invention |
| 5 Multi-hop knowledge | `test05_...` | 2-hop path with evidence, depth 1 empty, depth clamp |
| 6 Device B unavailable | `test06_test07_...` | local-only packet with corrected canonical fact |
| 7 Reconnection | same test | incremental sync applies only new changes; rebuild matches |
| 8 Multi-agent task | `jarvis-agents` + `test08_...` | order, skip, checkpoints, failure, replay |
| 9 Interrupted workflow | `test09_...` | wait persisted, resume after expiry, notify once |
| 10 Unauthorized tool | `jarvis-agents` + `test10_...` | unknown/shell/disallowed/vault tools refused |
| 11 Secret isolation | `test11_...` + storage feed test | vault canary absent from graph, packets, embedding requests, protocol and logs |
| 12 Prompt injection | `jarvis-agents` + `test10_...` | tool output untrusted; injected actions refused |
| 13 Memory deletion | `test13_...` | tombstone removes graph edges and local retrieval chunk |
| 14 Resource pressure | `resources` test + `test14_...` | LOW_MEMORY/EMERGENCY profiles, heavy refused, busy response |
| 15 Provider failure | `test15_...` + agents ledger test | lexical fallback, unavailable host embed, cloud privacy policy |
| 16 Duplicate external writes | agents ledger + `test16_...` | uncertain write refused, completed step not repeated |
| 17 Agent runaway | agents + `test10_...` | repeated call, max steps, token budget, cancellation, depth |
| 18 Stale graph protection | `test18_...` | corrected canonical value supersedes stale graph after reconnect |

## Benchmarks

See [BENCHMARK_RESULTS.md](BENCHMARK_RESULTS.md) for release host results at
1,000, 5,000, 10,000, 50,000 and 100,000 records. All are host numbers.

## Pre-existing failures

None. No existing test was skipped, weakened or removed.
