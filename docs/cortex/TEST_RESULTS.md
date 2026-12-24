# Cortex test results

All results below were observed on the development host (Linux x86_64, Rust
1.100.x) on 2026-12-23. No physical Galaxy A10, emulator, live cloud provider,
live Telegram or live Supabase call was run. Android results here are
cross-compiled binaries checked on the host (`readelf`), not executed on a
phone.

## Host verification summary

| Check | Result |
|---|---|
| `scripts/check.sh` (fmt, clippy, workspace tests, probe, setup-all, models, NDK temp, cargo deny, cargo audit, canary) | **ALL CHECKS PASSED** (exit 0) with `PATH` including `~/.cargo/bin` and `ANDROID_NDK_HOME` set |
| `cargo test --workspace` (inside check.sh) | **230 passed, 0 failed, 4 ignored** across all targets; see ignored tests below |
| `cargo fmt --all -- --check` | passed |
| `cargo clippy --workspace --all-targets -- -D warnings` | passed |
| `cargo deny check licenses` | passed (`licenses ok`; full deny passed in earlier pass) |
| `cargo audit` | exit 0, no vulnerabilities for 165 locked crates, **9 allowed warnings** (all `heapless 0.8.0` via `faster-hex 0.10.1` -> `jarvis-gateway`, reviewed individually in `RELEASE_READINESS.md`) |
| Canary secret leak scan | no leaks found |
| `cargo test -p jarvis-gateway --test cortex_e2e` | **2 passed** (real gateway + separate `cortexd` process; fixture provider is simulated transport verification only) |
| `cargo test -p jarvis-gateway --test r1_live -- --ignored` with real R1 + embeddings | **1 passed** (see real-model section) |
| `cargo test -p jarvis-gateway --test concurrency` | **7 passed** |
| `cortex-eval` (deterministic) | **238 total, 232 passed, 6 failed** (exit 1 by design; failures listed below) |
| `cortex-eval --live` (real R1) | **20 total, 4 passed, 16 failed** (exit 1; raw model outputs stored) |
| `cargo test -p jarvis-storage --release -- --ignored` | **1 passed** (`retrieval::tests::scan`) |
| Dashboard `npm run build` | passed |
| Dashboard `npx playwright test direct.spec.ts` | **1 passed** after extracting needed Ubuntu libraries and fonts into `/tmp/chromium-libs` (no root; `LD_LIBRARY_PATH` + `FONTCONFIG_FILE`) |
| Android cross-build | **built and packaged locally** for `aarch64-linux-android` and `armv7-linux-androideabi`; `ci/release.sh` exit 0; see `RELEASE_READINESS.md` |
| GitHub Actions workflow | YAML updated; not executed from this workspace |

## Deterministic evaluation failures (honest)

`cortex-eval` kept the original 200 scenarios (200/200 pass) and added 48
held-out scenarios (10 groups). **38 of 48 held-out scenarios pass.** The 6
failures are reported, not hidden:

- `paraphrase_routing` (4 failures): `detect_intent` does not recognize
  "what made us pick sqlite", "which of my projects are no longer active",
  "what did I promise to finish", "how do Orion and the budget relate".
- `temporal_corrections` (2 failures): `extract_from_text` yields no proposals
  for "I no longer work on Orion; I now work on Atlas" and "I used to prefer
  tea but now I prefer coffee".

All other held-out groups pass: ambiguous questions, conflicting memories,
2-hop graph traversal, unknown information, multi-step planning, tool argument
validation, hallucination refusal, evidence grounding.

## Real local model verification (R1)

- Model: `project-x-r1` Q4_K_M, 397,808,192 bytes, sha256
  `638df8c6e1be3b738ca73b6b8d07516ed1f8c665a6a2fb584612c953882292d0`,
  served by llama.cpp b5046 (`127.0.0.1:18094` chat, `127.0.0.1:18095`
  embeddings with `--embeddings --pooling mean`). Both `/health` returned ok.
- `r1_live` ran a real Device A gateway in the test process and a **separate
  Device B child process** with its own databases and paired mTLS identity.
  The test registered the real model/embedding endpoints, enabled owner-gated
  peer inference, seeded facts/memories/decisions, synced, and called all
  eight agents through `/v1/cortex/agent/run`.
- Result: all 8 agents returned `node:"device_b"`, `mode:"model"`,
  `model_used:"peer:<addr>"`, 18 tools available, durations ~1.0–1.9 s. The R1
  model replied with `{"tool":…}` instead of the `{"action":…}` agent protocol,
  so `tools_called` was empty and no tool ran; the runtime returned the model
  text as final output without a fallback marker. This is a real model
  limitation, not a simulated result.
- Embedding over the transport: `R1_EMBED_MTLS count=1 dimensions=896`.
- Device A stayed responsive during a Device B model run (local chat returned
  `route="memory"` `Pune`), and worked when Device B was stopped.
- llama-server logs recorded 21 chat completions and 3 embedding requests over
  the runs.
- Normal chat route for the queries tried was deterministic (`cortex_graph`,
  `memory`, or `memory_miss`), not the Reader model path; agent model mode and
  embedding exercised the real adapter.
- `stage14_router` (ignored test, expected grammar-constrained
  `{"tool":"clarify","args":{}}`) **failed** against R1; it is written for a
  specific Stage 14 adapter/model response and remains unverified.

## Ignored tests (investigated)

Four ignored tests exist; all are environment-gated:

1. `jarvis-gateway` `tests::stage14_router` — needs a local Stage 14 adapter
   model; run against R1 today it fails its exact-JSON assertion (recorded).
2. `jarvis-gateway` `r1_live::r1_live_model_and_distributed_device_b` — live
   R1 verification test added in this pass; passed when run with the real
   endpoints and `--ignored`.
3. `jarvis-storage` `retrieval::tests::scan` — release benchmark; passes with
   `cargo test -p jarvis-storage --release -- --ignored`.
4. `jarvis-voice` STT test — needs `WHISPER_MODEL` and `whisper-cli`; not run.

## Android build verification

- Engines built for both ABIs (llama.cpp b5046 `llama-server`/`llama-embedding`,
  whisper.cpp v1.7.5 `whisper-cli`, espeak-ng 1.52.0 `espeak-ng`) plus
  architecture-independent espeak-ng data (`en_dict`, phoneme data, lang,
  voices). `readelf -h` shows AArch64 / ARM; `readelf -d` NEEDED only
  `libc.so`, `libm.so`, `libdl.so` for tested binaries; no bundled shared
  libraries.
- Rust binaries built with `--release --locked` for both targets: `jarvis`
  (Primary CLI), `jarvisd` (Primary daemon), `cortexd` (Cortex daemon),
  `cortex-bench`. `jarvisd`/`cortexd` under 25 MB limit after stripping.
- `tools/package.py` builds separate Primary and Cortex archives with
  `SHA256SUMS`, `manifest.json`, `sbom.json`, config examples and start
  scripts; `ci/release.sh` validates checksums, manifest, executable bits, ELF
  machine and absence of `.gguf` files (exit 0).

## Dashboard verification

- `direct.spec.ts` passed against a real temporary gateway + SQLite database
  and real Next.js production server with a Supabase-compatible auth fixture.
  It covers chat, tasks/approvals/progress, providers, routing, embeddings,
  Google, backup, direct-mode auth rejection, memory corrections, decisions,
  conversations, queue, voice, workers, patches, restart persistence and
  Cortex UI presence.
- Desktop Overview screenshot was inspected (`1440x900`): sidebar, cards,
  charts, offline status and error banner render; the "Refresh failed.
  Displayed data may be stale." banner shows a non-fatal telemetry fetch
  failure in direct-mode test setup.
- Mobile layout was not screenshot-inspected; responsive classes exist and no
  missing dashboard capability was identified from source review.

## Cloud-first architecture pass (2026-12-24)

All results below are host checks unless stated. No cloud provider credentials
or physical phones were available; live cloud calls were **not** run.

| Check | Command | Result |
|---|---|---|
| Format | `cargo fmt --all -- --check` | Pass |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` | Pass after fixing one `peer.rs` match pattern (`manual_unwrap_or`) |
| Workspace tests | `cargo test --workspace` | **230 passed, 0 failed**, 4 ignored (live/external tests) |
| Provider routing unit tests | `cargo test -p jarvis-gateway --lib providers::tests` | Pass (5/5): Gemini alias/endpoint, default cost unknown, automatic cloud-first excludes paid, free_only excludes unknown/paid, unknown ordered before paid |
| Peer authorization | `cargo test -p jarvis-gateway --lib peer::` | Pass (2/2): owner-gated + accounted, vault refusal/embedding gated; role value validated (invalid → conversation) |
| Cortex parser/host | `cargo test -p jarvis-cortex host::tests` | Pass (2/2): action/final/clarify plus `{tool,arguments}` alias, scoped tools/agent run |
| Two-process E2E | `cargo test -p jarvis-gateway --test cortex_e2e` | Pass (2/2): gateway + separate `cortexd` child over mTLS with loopback fixture model; cloud-first agent attempt and deterministic fallback exercised, not live cloud |
| Cloud-first setup | `bash ci/xcore-setup-test.sh` | Pass; Groq and Gemini provider setup scenarios, optional embeddings/voice, offline completion with no model files |
| Dashboard typecheck | `cd dashboard && npx tsc --noEmit` | Pass |
| Dashboard build | `cd dashboard && npm run build` | Pass |
| Android cross-build | NDK r26d + `tools/build-engines.sh target/j16`; `cargo build --release --locked --target {aarch64-linux-android,armv7-linux-androideabi} ...` | Pass for `jarvis`, `jarvisd`, `cortexd`, `cortex-bench` (pinned llama.cpp b5046, whisper.cpp v1.7.5, espeak-ng 1.52.0 downloaded and SHA-256 verified) |
| Packaging + validation | `python3 tools/package.py`, `bash ci/release.sh` | Pass for Primary, Cortex and optional local-inference add-on in both ABIs; `ci/release.sh` verified checksums/manifests, ELF machines, no `.gguf`, Primary has no llama/profiles, add-on has llama binaries/profile/fetch-models/README |
| Workspace check script | `bash scripts/check.sh` | The first run failed only at clippy (`manual_unwrap_or`); after the fix, format/clippy/workspace tests/probe/setup-all/model-download/NDK checks/cargo-deny/audit-warning/canary pass. The script was not re-run end to end after the one-line fix; its component steps were run and passed as listed above. |

### Memory without llama-server (release `cortex-bench`, 10k records)

`env -u CORTEX_MODEL_ENDPOINT -u CORTEX_MODEL_NAME -u CORTEX_INFERENCE_PEER
-u CORTEX_AGENT_MODE ./target/release/cortex-bench --records 10000 --profile P`

| Profile | Idle RSS (KiB) | Peak RSS (KiB) | Detail |
|---|---:|---:|---|
| idle | 12,348 | 12,348 | empty runtime |
| sync | 11,376 | 16,152 | 500 applied, 9.66 s |
| embeddings | 11,728 | 12,196 | 50 fake-embedder retrievals, 0 vectors |
| agent | 10,872 | 11,280 | deterministic agent `done`, 0.022 s |
| model | 12,064 | 12,472 | no model configured; deterministic fallback `deterministic_after_model_failure`, 0.012 s |
| combined | 12,204 | 14,860 | sync 200 applied + retrieval/context + agent, 3.60 s |

No `llama-server` process was started or present in these runs. Host x86_64
numbers only; Android phone memory was not measured. The previous pass's real
R1 host results remain historical; the cloud-first host was not re-tested with
the real R1 model because no model servers were running after the runner reset.
