# Project X Cortex — final report

Date: 2026-12-22. Branch: `freebuff/c21b5b1e858ef4dbc3e69af7`.
Nothing was pushed, published, deployed or installed on a phone in this pass.
Host results are host results; device validation is still required.

## What was completed in the production readiness pass

- **Phase 0 — baseline.** Worktree audited; no binaries or secrets; checkpoint
  committed. Existing systems preserved.
- **Phase 1 — gateway blocking eliminated.** File-backed HTTP/Telegram/voice
  and background paths now use detached per-request gateway sessions with their
  own SQLite connections; the global mutex is no longer held across peer,
  network, inference, tool or agent calls. Task transitions are conditional in
  SQL, cancel is cooperative for running tasks, and orphaned execution markers
  are cleared on start. Covered by `tests/concurrency.rs` (7 passed).
- **Phase 2 — agent intelligence.** All eight built-in agents have deterministic
  evidence-backed pipelines on Device A (memory, knowledge graph, research,
  planning, productivity, reflection, monitoring, workflow) plus scoped tools
  with no shell/vault/file access. Chat and `/v1/cortex/agent/run` fall back to
  the local deterministic agent when Device B cannot run an agent. Optional
  model mode requires owner opt-in. `cortexd` now runs a production host with
  real tools and optional local model/embedding endpoints.
- **Phase 3 — model and embedding routing.** Device B can use local endpoints
  or owner-approved peer inference/embedding through Device A
  (`inference.request`, `inference.cancel`, `embedding.request`) with daily
  quota accounting, bounded deadlines/cancellation and vault refusal; default
  off. Added `free_only` routing mode so paid providers are never silently
  selected.
- **Phase 4 — large-scale sync.** Adaptive bounded batching (32→128→8) with
  cooperative yields; `sync_all` cap raised to 20,000 batches. The 100,000-record
  host benchmark now completes (`complete:true`) in 110.17 s sync.
- **Phase 5 — proactive/workflow notifications.** Durable gateway inbox with
  dedupe, vault refusal, Telegram outbox queueing for a paired owner, and
  `/v1/notifications` + `/v1/notifications/ack` for Android/dashboard; proactive
  workflow tick delivers into the inbox.
- **Phase 6 — dashboard.** Added peer settings allowlist and a live
  notification inbox with acknowledge actions to the Proactive screen; typecheck
  passes. The workflow builder remains a validated JSON editor.
- **Phase 7 — Android packaging/CI.** Existing CI workflows define NDK r26d
  checks and release-candidate artifact builds, and the install script passes
  syntax check. No Android artifact was built in this VM (no NDK).
- **Phase 8 — security tooling.** `cargo deny check` passed (advisories, bans,
  licenses, sources). The three ignored tests are environment-gated and
  documented; the storage release benchmark passes when run with `--ignored`.
- **Phase 9 — 200-scenario evaluation.** `cortex-eval` ran 200 deterministic
  scenarios across routing, agents, memory, safety and notifications:
  **200 passed, 0 failed**. Host-only, no live model/network.
- **Phase 10 — documentation.** Added [RELEASE_READINESS.md](RELEASE_READINESS.md),
  [INTELLIGENCE_EVALUATION.md](INTELLIGENCE_EVALUATION.md),
  [A10_FIRST_BOOT.md](A10_FIRST_BOOT.md); updated implementation state,
  limitations, benchmark results, deployment guide, test results, progress and
  device checklist.

## Verification on host

- `cargo fmt --all -- --check`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed.
- `cargo test --workspace --no-fail-fast`: passed, 0 failed (3 environment-gated
  ignored tests). Exact suite counts are in `TEST_RESULTS.md`.
- `cargo test -p jarvis-gateway --test cortex_e2e`: 2 passed.
- `cargo test -p jarvis-gateway --test concurrency`: 7 passed.
- `cargo run -p jarvis-gateway --bin cortex-eval`: 200/200 passed.
- `cargo deny check`: passed.
- `cargo audit`: exit 0, no vulnerabilities (9 allowed transitive warnings).
- Dashboard `npx tsc --noEmit`: passed.
- 100,000-record release host benchmark: `complete:true`.

## Not verified (do not claim)

- Physical Galaxy A10 installation, boot survival, SELinux, battery/thermal and
  24-hour soak; follow [A10_FIRST_BOOT.md](A10_FIRST_BOOT.md).
- Android cross-compile in this VM (blocked: NDK/clang missing); CI workflow
  not run from this workspace.
- Live cloud/LLM model calls, live embedding model, live Telegram delivery and
  live web search provider.
- Dashboard interaction in a browser (Playwright browser cannot launch:
  `libglib-2.0.so.0` missing). Dashboard screens were not visually inspected.
- End-to-end `scripts/check.sh`.

## Remaining risks and gaps

- Deterministic extraction and agent pipelines are evidence-based but have
  limited coverage of complex natural-language statements; live model quality
  is unmeasured.
- Endpoint model/peer paths are host-tested (unit) but not exercised on two
  physical devices with a real model.
- Workflow builder is JSON-based; schedules/quiet hours use UTC; Android client
  notification polling UI is not in this repository.
- `web.read` validates the initial URL/DNS but does not re-check redirect
  destinations against private ranges (elevated residual risk if redirects are
  enabled by the HTTP client configuration).
- Host benchmark numbers do not represent phone performance.

## Commands

```sh
. "$HOME/.cargo/env"
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --no-fail-fast
cargo test -p jarvis-gateway --test cortex_e2e
cargo run -p jarvis-gateway --bin cortex-eval
cargo deny check
cd dashboard && npx tsc --noEmit && npm run build
```

Benchmarks:

```sh
cargo build --release -p jarvis-cortex --bin cortex-bench
./target/release/cortex-bench --records 1000 --records 5000 --records 10000
./target/release/cortex-bench --records 50000
./target/release/cortex-bench --records 100000
```

Deployment, pairing and first boot:
[DEPLOYMENT_GUIDE.md](DEPLOYMENT_GUIDE.md),
[A10_FIRST_BOOT.md](A10_FIRST_BOOT.md),
[RELEASE_READINESS.md](RELEASE_READINESS.md).

## Deliverable checklist

- [x] Gateway blocking eliminated and concurrency-tested on host
- [x] All eight agents complete real deterministic tasks
- [x] Model/embedding routing with owner-gated peer inference and `free_only`
- [x] Large-scale sync completes 100,000 records on host
- [x] Proactive/workflow notification delivery + inbox + Telegram queue
- [x] Dashboard notification inbox and allowlists (typecheck; browser unviewed)
- [x] 200-scenario evaluation (200/200, host-only)
- [x] Release readiness, intelligence evaluation and A10 first-boot docs
- [ ] Android artifact build in this workspace (use CI workflow; not run here)
- [ ] Physical Galaxy A10 validation
- [ ] Live model/provider/Telegram verification
- [x] `cargo audit` (0 vulnerabilities, 9 allowed transitive warnings)
- [ ] Full `scripts/check.sh` end to end
- [ ] Review/accept the 9 `cargo audit` warnings

## Final software verification and Android release pass (2026-12-23)

This pass resolved the remaining software blockers that could be completed
without physical devices or cloud credentials. It did not change the feature
set and did not push or deploy anything.

- **Android release candidates built locally.** NDK r26d cross-built
  llama.cpp b5046, whisper.cpp v1.7.5 and espeak-ng 1.52.0 for `arm64-v8a` and
  `armeabi-v7a`, then built `jarvis`, `jarvisd`, `cortexd` and `cortex-bench`
  with `--release --locked` for `aarch64-linux-android` and
  `armv7-linux-androideabi`. `tools/build-engines.sh` now patches espeak-ng's
  network sonic fetch and builds architecture-independent espeak-ng data
  (including `en_dict`). `tools/package.py` builds separate Primary and Cortex
  archives with checksums, manifests, config examples and start scripts;
  `ci/release.sh` passes (exit 0). The workflow file was updated and
  syntax-checked but not run in CI.
- **Real local R1 verification.** A real gateway and a separate Device B child
  process were run with the checksum-verified `project-x-r1` Q4_K_M model.
  All eight agents ran model mode on Device B through owner-gated peer
  inference over mTLS (`model_used:"peer:…"`, 18 tools available); R1 answered
  with `{"tool":…}` instead of the agent `{"action":…}` protocol, so no scoped
  tool ran and no fallback was marked. Real embeddings returned 896-dimension
  vectors over the transport. Device A stayed responsive while Device B ran a
  model agent and when Device B was stopped. Deterministic chat/memory paths
  answered the memory questions; llama-server logs confirmed 21 chat and 3
  embedding requests.
- **Distributed E2E.** The fixture two-process E2E test still passes 2/2 after
  the `HostModel` peer-fallback fix; the fixture provider is simulated and is
  reported separately from the live R1 run.
- **Benchmarks.** `cortex-bench` now records idle/peak RSS (`VmRSS`/`VmHWM`),
  embedding index storage, traversal p50/p95 and six separate memory profiles;
  1k/5k/10k/50k/100k host runs and profiles are in
  [BENCHMARK_RESULTS.md](BENCHMARK_RESULTS.md). These are host numbers, not
  phone numbers.
- **Evaluation.** Deterministic `cortex-eval` is now 238 scenarios: 232 passed,
  6 failed (held-out paraphrase routing and temporal-correction extraction).
  Separate live-model `cortex-eval --live` scored 4/20 through real R1; raw
  outputs are reported. Deterministic accuracy is not presented as model
  intelligence.
- **Dashboard.** Playwright Chromium was made runnable by extracting Ubuntu
  libraries and fonts into `/tmp/chromium-libs` (no root). `direct.spec.ts`
  passed; a desktop Overview screenshot was inspected; all listed dashboard
  capabilities exist in source. Mobile layout was not screenshot-inspected.
- **Quality gates.** `scripts/check.sh` passed end to end (`ALL CHECKS PASSED`)
  with `cargo` and NDK env available; workspace tests 230 passed, 0 failed,
  4 environment-gated ignored tests. The ignored storage benchmark passes when
  run explicitly; `stage14_router` fails against R1 because it asserts a
  specific Stage 14 adapter response. The 9 `cargo audit` warnings are all
  `heapless 0.8.0` via `faster-hex 0.10.1` and were reviewed individually in
  [RELEASE_READINESS.md](RELEASE_READINESS.md).

Still external or hardware-blocked: physical Galaxy A10 install/boot/SELinux,
on-phone pairing and benchmarks, 24-hour soak and battery/thermal, Telegram
and live web search, authorized cloud provider calls, and a CI run of the
Android workflow.

## Cloud-first architecture change (2026-12-24)

Project X now uses cloud-first intelligence with an offline-capable
deterministic core. Cloud requests route only through Device A's authorized
provider gateway; Device B never requires provider credentials. Automatic
routing is cloud-first (free → unknown → optional local) and never silently
picks paid; `free_only` requires explicitly verified free providers. Setup and
packaging no longer require R1, GGUF files or `llama-server`. The optional
`jarvis-local-inference-<version>-<arch>.tar.zst` add-on preserves llama.cpp
and the existing local-model APIs, CLI and R1 compatibility behind explicit
configuration. Embeddings and voice remain independent and optional.

Implemented and verified on host: provider routing and role-aware cloud calls,
peer role validation, cloud-first agents and deterministic fallback, tool-JSON
alias parsing, provider setup kinds, lightweight Primary/Cortex archives plus
add-on, dashboard provider controls, release validation, 230 tests, E2E, setup
test, dashboard build, Android cross-build and no-`llama-server` memory
profiles (about 11–16 MiB Cortex RSS on host). Not verified: live cloud
provider calls (no credentials), physical Galaxy A10 operation, streaming
consumption, and a real R1 re-run on the cloud-first host. Details:
[CLOUD_FIRST_ARCHITECTURE.md](CLOUD_FIRST_ARCHITECTURE.md) and
[TEST_RESULTS.md](TEST_RESULTS.md).
