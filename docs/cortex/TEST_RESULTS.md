# Cortex test results

All results below were observed on the development host (Linux x86_64, Rust
1.100.0/1.100.1) on 2026-12-22. No Galaxy A10, Android build, emulator, live
model, live provider, live Telegram, live web-search provider or live Supabase
call was run. Host results are not device results.

## Production readiness pass (Phases 0–10)

| Command | Result |
|---|---|
| `cargo test --workspace --no-fail-fast` | **229 passed, 0 failed, 3 ignored** (exit 0) |
| `cargo fmt --all -- --check` | passed (exit 0) |
| `cargo clippy --workspace --all-targets -- -D warnings` | passed (exit 0) |
| `cargo deny check` | passed: `advisories ok, bans ok, licenses ok, sources ok` (exit 0) |
| `cargo audit` | exit 0: **no vulnerabilities** reported for 165 locked crates; **9 allowed warnings** (RUSTSEC-2026-0574…0582, transitive unsound/race advisories reported as warnings). Installed in this pass. |
| `cargo test -p jarvis-gateway --test cortex_e2e` | **2 passed** (real gateway + separate `cortexd` process, mTLS) |
| `cargo test -p jarvis-gateway --test concurrency` | **7 passed** (unresponsive/slow/disconnected peer, background sync, late cancel, concurrent chat/task state) |
| `cargo run -p jarvis-gateway --bin cortex-eval` | **200 scenarios, 200 passed, 0 failed** (host-only deterministic evaluation; see `INTELLIGENCE_EVALUATION.md`) |
| `cargo test -p jarvis-storage --release -- --ignored` | **1 passed** (release benchmark; the only storage ignored test) |
| `cargo build --release -p jarvis-cortex --bin cortex-bench` + `--records 100000` | completed, `complete:true`, 100,000 relationships, 110.17 s sync (host) |
| Dashboard `npx tsc --noEmit` | passed (exit 0) |
| Dashboard `npm run build` | passed (exit 0) after the inbox UI change |
| Dashboard Playwright/browser interaction | not run: Chromium cannot launch (host missing `libglib-2.0.so.0`); screens were not viewed |
| `scripts/cortex-android-install.sh` | `bash -n` syntax check passes; not executed |
| Android cross-compile | not run here: `ANDROID_NDK_HOME` unset and no `aarch64-linux-android-clang`; CI workflows define the NDK r26d build |
| `docs/openapi.json` | regenerated from gateway `schema()` (contract test passes) |
| `scripts/check.sh` end to end | not run as one command; the individual checks above were run |

## Suite breakdown (workspace run)

| Suite / target | Passed | Ignored | Notes |
|---|---|---|---|
| jarvis-agents | 7 | 0 | runtime + built-in definitions |
| jarvis-android | 6 | 0 | existing |
| jarvis-brain | 17 | 0 | existing |
| jarvis-core (lib + `tests/platform.rs`) | 4 | 0 | existing |
| jarvis-cortex `src/lib.rs` | 21 | 0 | includes new `host::` tests and acceptance tests |
| jarvis-gateway `src/lib.rs` (two targets) | 90 | 1 | includes new `agents_local::`, `notify::`, `peer::` tests; ignored: Stage 14 live llama-server |
| jarvis-gateway `tests/concurrency.rs` | 7 | 0 | new |
| jarvis-gateway `tests/cortex_e2e.rs` | 2 | 0 | two-process E2E |
| jarvis-gateway `tests/socket.rs` | 1 | 0 | existing |
| jarvis-graph | 7 | 0 | temporal graph incl. multi-valued predicates |
| jarvis-services | 12 | 0 | includes cluster transport ops |
| jarvis-storage | 47 | 1 | ignored: release benchmark (passes when run with `--release --ignored`) |
| jarvis-voice (two targets) | 8 | 1 | ignored: needs `WHISPER_MODEL` and `whisper-cli` |
| **Total** | **229** | **3** | 0 failed |

(The other small suites in the workspace run are included in the total; no
test was skipped, weakened or removed.)

## Ignored tests (investigated)

Exactly three ignored tests exist; all are environment-gated, not hidden
failures:

1. `jarvis-storage` `retrieval::tests::scan` — `#[ignore = "release benchmark"]`.
   Run explicitly: `cargo test -p jarvis-storage --release -- --ignored` ->
   1 passed.
2. `jarvis-gateway` `tests::stage14_router` — requires a local Stage 14
   `llama-server` with the adapter enabled; not available here.
3. `jarvis-voice` `tests::...` — requires `WHISPER_MODEL` and `whisper-cli`;
   not available here.

## Two-process end-to-end test coverage

`crates/jarvis-gateway/tests/cortex_e2e.rs` starts a real gateway (Device A) and
a separate child process running `cortexd` (Device B), each with its own
databases and OpenSSL-generated mTLS identity files. It verifies pairing,
canonical sync/graph creation, graph answers through chat, vault canary absence
(403 on graph query and absent from `graph.db`), graph expand, the memory agent
completing deterministically without a model (proposals not persisted),
research failing honestly without a provider, local chat while Device B is
stopped, and incremental sync after reconnect.

## Earlier pass results (for history)

The second implementation pass recorded 213 passed / 0 failed / 3 ignored and
dashboard `npm run build` passing. The production pass adds 16 passing tests
(4 agent-local, 1 notification, 7 concurrency tests were already counted
separately in the 229 total above) and the 200-scenario evaluation binary.
No prior test was removed or weakened.
