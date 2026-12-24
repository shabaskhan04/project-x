# Release candidate readiness report

Updated: 2026-12-23 (final software verification and Android release pass).
Branch: `freebuff/c21b5b1e858ef4dbc3e69af7`.
Nothing was pushed, published, deployed or installed on a physical phone.

## Verdict

**Android release-candidate archives were built and verified locally for both
ABIs, a real local R1 model and the two-process Device B path were exercised,
and browser interaction tests pass on this host. Physical Galaxy A10 hardware
tests, live cloud providers and phone performance numbers are still not
verified.** This report separates measured host/Android-binary results from
unverified device or external-provider items.

## Exact Git commit

- Base release-candidate commit before this pass: `9abcec4`
  (`Merge remote main into production readiness pass`).
- Exact code/final-pass checkpoint commit: `388b5feeddece9a791e0f0681c89047930e85b40`
  (`Finish Android release candidates, real R1 verification and final checks`),
  parent `9abcec4`. All code changes, the new `r1_live` test, updated reports
  and docs are in this commit.
- `BENCHMARK_RESULTS.md` (completed 100k run) and this commit-hash entry are
  committed in a docs-only follow-up commit on top of `388b5fe`; the tested
  code is unchanged by it. No push was done.

## Feature status

| Area | State | Evidence |
|---|---|---|
| Android engine cross-build (llama.cpp b5046, whisper.cpp v1.7.5, espeak-ng 1.52.0) | Done, locally built | `target/native/{arm64-v8a,armeabi-v7a}`; ELF machines AArch64 / ARM; NEEDED only `libc`, `libm`, `libdl`; espeak-ng data with `en_dict` + phoneme data built on host |
| Android Rust binaries (Primary `jarvis`, `jarvisd`; Cortex `cortexd`, `cortex-bench`) | Done, locally built | `target/{aarch64-linux-android,armv7-linux-androideabi}/release`; NDK r26d clang, `--locked`; stripped and packaged |
| Installation archives + checksums | Done, locally verified | `dist/jarvis-0.1.0-{aarch64,armv7}.tar.zst` and `dist/jarvis-cortex-0.1.0-{aarch64,armv7}.tar.zst`; `ci/release.sh` exit 0; `dist/android-SHA256SUMS` |
| CI workflow for Android artifacts | Updated and syntax-checked | `.github/workflows/release-candidates.yml` builds both crates/binaries, runs `tools/package.py` and `ci/release.sh`, uploads both archive families; **CI not executed from this workspace** |
| Real local R1 model (`project-x-r1` Q4_K_M, sha256 `638df8c6…292d0`) | Verified on host through real gateway + separate Device B process | `crates/jarvis-gateway/tests/r1_live.rs` (ignored, run manually with `--ignored`): 1 passed; llama-server log recorded 21 chat completions and 3 embeddings |
| Real model through eight agents on Device B | Exercised, with an honest model limitation | All 8 agents ran `mode:"model"`, `node:"device_b"`, `model_used:"peer:<addr>"` over mTLS peer inference from a separate process; R1 returned `{"tool":…}` JSON instead of the `{"action":…}` protocol, so `tools_called` was empty and the runtime treated the text as final output (see limitations) |
| Device B peer inference / embedding over mTLS | Done on host with real model | Agent calls above plus `R1_EMBED_MTLS count=1 dimensions=896` over the paired peer channel |
| Device A responsive while Device B busy/offline | Verified on host | Concurrent local chat returned `route="memory"` `Pune` during a Device B model run; after child stop, local chat and offline Device B status still work |
| Deterministic evaluation | Done, failures reported honestly | `cortex-eval`: **238 scenarios, 232 passed, 6 failed** (original 200/200 plus 38/48 held-out scenarios; failures in paraphrase routing and temporal-correction extraction) |
| Live-model evaluation (separate) | Done, low score reported honestly | `cortex-eval --live`: **4/20 passed** through real R1; raw outputs kept in the JSON report |
| Benchmarks 1k–100k + memory profiles | Done on host | `cortex-bench` (new fields: idle/peak RSS, embedding index, traversal p50/p95, profiles); see [BENCHMARK_RESULTS.md](BENCHMARK_RESULTS.md) |
| Dashboard browser tests | Done on host after extracting Ubuntu libs to `/tmp` (no root) | `npx playwright test direct.spec.ts` **1 passed**; desktop Overview screenshot inspected; mobile layout not screenshot-inspected (see limitations) |
| Dashboard capabilities | Present and covered by direct test | Graph explorer, agents, workflow builder/dry-run, telemetry, notification inbox + acknowledge, memory corrections, sync status, offline/error states |
| `scripts/check.sh` | Run end to end with cargo/NDK env | See [TEST_RESULTS.md](TEST_RESULTS.md) for exact result |
| `cargo audit` 9 warnings | Reviewed individually | All 9 are `heapless 0.8.0` unsound warnings via `faster-hex 0.10.1` -> `jarvis-gateway`; details below |
| Physical Galaxy A10 | **Not verified** | No device or emulator available; follow [A10_FIRST_BOOT.md](A10_FIRST_BOOT.md) |
| Live cloud providers / paid inference | **Not tested** | No credentials and no paid-inference authorization; not used |

## Installation archive locations and checksums

Local paths (not committed; rebuild with the commands below):

| Archive | SHA-256 |
|---|---|
| `dist/jarvis-0.1.0-aarch64.tar.zst` | `3a2ee18365db87ccdd6d0aa3bf95f45ca56f97e119e14b94ab14c620d6602854` |
| `dist/jarvis-cortex-0.1.0-aarch64.tar.zst` | `fb6ea614687266ce1c2986a25232f491e0629fa089c4e915e79445307b3013c5` |
| `dist/jarvis-0.1.0-armv7.tar.zst` | `02fdac586d2a9fed50c8196e71c984a7a4c1d3c07ca0d4f1a6aec29c6c067786` |
| `dist/jarvis-cortex-0.1.0-armv7.tar.zst` | `f2c42c489e2644020bdfc5a180024a6173703fdbb98ce4a83a099797a082df19` |

`dist/android-SHA256SUMS` contains the same values. Reproduce:

```sh
export ANDROID_NDK_HOME="$HOME/android-ndk/android-ndk-r26d"
export PATH="$HOME/.local/bin:$PATH"
bash tools/build-engines.sh target/j16   # after downloading/extracting pinned sources
# then build jarvis/jarvisd/cortexd/cortex-bench for both targets with NDK clang env
python3 tools/package.py
bash ci/release.sh
```

Primary archive (`jarvis-0.1.0-<arch>.tar.zst`): `jarvis-cli`, `jarvisd`,
`llama-server`, `llama-embedding`, `whisper`, `espeak-ng`, `espeak-ng-data`,
`release/` scripts/config (`boot.sh`, `install.sh`, `services.toml`, profiles,
prompts), docs, scripts, `deploy/cortex/*.env.example`, `probe.sh`,
`watchdog.sh`, licence files, `ABI`, `sbom.json`, `SHA256SUMS`, `manifest.json`.

Cortex archive (`jarvis-cortex-0.1.0-<arch>.tar.zst`): `cortexd`,
`cortex-bench`, `start-cortex.sh`, `scripts/cortex-android-install.sh`,
`deploy/cortex/cortex.env.example`, `deploy/cortex/primary.env.example`,
`docs/cortex/*`, `ABI`, `sbom.json`, `SHA256SUMS`, `manifest.json`.

Verified by `ci/release.sh`: archive checksums, manifest equality, executable
bits, ELF machine (`AArch64` / `ARM`), no `*.gguf`, `cortexd` <= 25 MB.

## Full dependency requirements

- Device A (Primary): rooted Galaxy A10 (LineageOS 18.1, 2 GB RAM, arm64-v8a
  or armv7), SQLite (bundled), `jarvisd` + `jarvis` CLI. Optional local
  engines (llama-server, whisper, espeak-ng) are in the Primary archive; no
  model file is bundled. Cloud providers are optional and need owner keys.
- Device B (Cortex): same device class; `cortexd` archive; paired mutual-TLS
  identity (`node.der`, `key.der`, `peer.der`); state directories; optional
  local model/embedding endpoint or owner-enabled peer inference to Device A.
- Host tooling: Rust toolchain with `aarch64-linux-android` and
  `armv7-linux-androideabi` targets, NDK r26d, CMake 3.22+, zstd, Python 3,
  OpenSSL (identity generation), Node 20+ and Playwright for dashboard tests.
- Local model (for this verification): `project-x-r1-Q4_K_M.gguf`
  (397,808,192 bytes, sha256 `638df8c6e1be3b738ca73b6b8d07516ed1f8c665a6a2fb584612c953882292d0`)
  served by llama.cpp b5046; chat on `127.0.0.1:18094`, embeddings
  (`--embeddings --pooling mean`) on `127.0.0.1:18095`.

## Device A installation (rooted A10)

1. Copy the Primary archive to the phone and unpack it into a private
   directory (for example `/data/adb/jarvis`); `release/install.sh` installs
   binaries, scripts and service definitions.
2. Keep secrets out of files; use `/local/token` on the local socket and the
   vault endpoints. A model `.gguf` must be copied separately and is never
   included in the archive.
3. Install/start the boot service with the existing build scripts (Magisk
   `service.d` or `release/boot.sh`). First-boot checks are in
   [A10_FIRST_BOOT.md](A10_FIRST_BOOT.md).

## Device B installation (rooted A10)

1. Unpack `jarvis-cortex-0.1.0-<arch>.tar.zst` on the phone (for example
   `/data/adb/jarvis-cortex`).
2. Run `scripts/cortex-android-install.sh` as root with `CORTEX_BIN` pointing to
   the unpacked `cortexd`, or copy `cortexd` to the private prefix and use
   `start-cortex.sh` / the generated Magisk boot script.
3. Set mode 600 on `node.der`, `key.der`, `peer.der`; set `CORTEX_*` variables in
   `cortex.env` from `deploy/cortex/cortex.env.example`.
4. Start: `cortexd extension --db … --graph … --main … 0.0.0.0:9844`.
   The device runs the deterministic agent pipelines by default; set
   `CORTEX_AGENT_MODE=model` plus `CORTEX_MODEL_ENDPOINT`/`CORTEX_EMBED_ENDPOINT`
   or `CORTEX_INFERENCE_PEER` to enable model steps.

## Pairing instructions

1. Generate one Ed25519 identity per device with OpenSSL (subject
   `CN=jarvis.local`, SAN `DNS:jarvis.local`, basicConstraints CA:FALSE) and
   export `node.der` + PKCS#8 `key.der`.
2. Exchange exact certificate pins: copy Device A's `node.der` to Device B as
   `peer.der`, and Device B's `node.der` to Device A as `peer.der`. Both
   directions are pinned (mutual TLS).
3. Set `JARVIS_CORTEX_ADDR=<device-b-ip>:9844` and `JARVIS_CORTEX_DIR` on
   Device A; set `CORTEX_INFERENCE_PEER=<device-a-ip>:<listen>` and
   `CORTEX_INFERENCE_DIR` on Device B when peer inference is wanted.
4. On Device A, enable owner-gated inference only if intended:
   `POST /v1/cortex/peer {"inference_enabled":true,"embedding_enabled":true,"max_tokens_per_day":…}`.
   Verify with `GET /v1/cortex/status` (`availability:"live"`) and
   `POST /v1/cortex/sync`.

## Tailscale configuration

- Put both devices on the same private tailnet; use the Tailscale IP or MagicDNS
  name as `JARVIS_CORTEX_ADDR` / `CORTEX_INFERENCE_PEER` (port 9844). Do not
  enable Funnel or public exposure; the peer listener still requires mutual TLS
  pins. Local Wi-Fi LAN addresses work the same way without Tailscale.

## Provider setup

- Cloud providers are optional and off by default. Add them with
  `POST /v1/providers` (owner scope) and routing modes; use `free_only` to
  avoid paid providers, `offline_only` to disable cloud. Keys are sealed in the
  gateway state; never place keys in archive files or chat.
- Local model on Device A: `POST /v1/models` with a `.gguf` path (hashed),
  enabled endpoint, context/threads/generation bounds, then
  `POST /v1/cortex/peer` to allow Device B inference if needed.
- Embeddings: `PUT /v1/embedding` with `provider:"custom"`, loopback endpoint
  and model name. Device A must be able to reach the endpoint from its host.
- No paid provider was called in this pass. Live cloud verification remains an
  owner-authorized activity.

## First boot verification

Follow [A10_FIRST_BOOT.md](A10_FIRST_BOOT.md): install, start, verify local
socket/HTTP owner auth, pairing/certificate pins, sync, graph answer, device
offline fallback, vault canary absence, notification display/ack and battery
observation. Record results in `docs/device-checklist.md`.

## Recovery procedures

- Device B unavailable: Device A keeps deterministic chat/memory/agents;
  `GET /v1/cortex/status` reports `availability:"offline"`, logs fall back to
  local rules. Restart `cortexd` and re-run `POST /v1/cortex/sync`.
- Corrupt or lost Device B state: stop `cortexd`, remove/backup
  `cortex.db` and `graph.db`, restart and run a full sync from Device A
  (`cortexd sync --rebuild` from the CLI or gateway sync endpoint).
- Pairing failure: verify `peer.der` pins match the other side's exact
  `node.der`, check clocks and tailnet reachability; regenerate both pins as a
  pair if a key was lost.
- Upgrade/rollback: `cortexd` state is additive; keep a copy of `state/` and
  `cortex.env` before replacing binaries; see
  [UPGRADE_ROLLBACK.md](UPGRADE_ROLLBACK.md).
- Model/provider failure: agents fall back to deterministic pipelines; bad
  provider keys can be removed with `DELETE /v1/providers`; local model rows
  with `DELETE /v1/models`.

## Remaining hardware and external tests

1. Physical Galaxy A10 install/start of both archives, boot survival with
   Magisk/LineageOS, SELinux enforcing behavior and storage permissions.
2. On-phone mTLS pairing and peer inference/embedding timing (host numbers do
   not represent the phone).
3. Phone benchmarks (RSS, DB sizes, sync, retrieval p50/p95, traversal) and the
   24-hour soak/battery/thermal measurements. Do not extrapolate from host.
4. Android notification display/ack, Telegram network delivery, and live web
   search provider behavior.
5. Live cloud/LLM provider calls only with owner credentials and permitted
   quotas.
6. GitHub Actions run of `.github/workflows/release-candidates.yml` to confirm
   CI-built archives and upload (the workflow file was syntax-checked here, not
   run in CI).

## Review of the nine `cargo audit` warnings

`cargo audit` exits 0 with 9 warnings, all for `heapless 0.8.0`, pulled only by
`faster-hex 0.10.1` -> `jarvis-gateway` (used for SHA-256 hex formatting and
hex decode in backup/nonce code; no direct heapless use):

| Advisory | Issue | Assessment |
|---|---|---|
| RUSTSEC-2026-0574 | `FindMutView::pop` use-after-free | Affected API not used by faster-hex hex encode/decode; low exposure |
| RUSTSEC-2026-0575 | `Spsc::peek` relaxed ordering | Not used in gateway path; low exposure |
| RUSTSEC-2026-0576 | `IndexMap::truncate` inconsistent state | Not exported/used through faster-hex; low exposure |
| RUSTSEC-2026-0577 | Panicking `Drop` UB | Not triggered by hex conversions; low exposure |
| RUSTSEC-2026-0578 | `SortedLinkedList::zeroize` inconsistent state | Not used; low exposure |
| RUSTSEC-2026-0579 | `Deque::try_from` full-queue bug | Not used; low exposure |
| RUSTSEC-2026-0580 | Treiber stack race | Not used; low exposure |
| RUSTSEC-2026-0581 | `Deque::make_contiguous` invariant | Not used; low exposure |
| RUSTSEC-2026-0582 | `IndexMap::insert` `u16::MAX` invariant | Not used; low exposure |

All are fixed in heapless >= 0.9.4; upgrading requires a faster-hex release or
removing faster-hex. Accepted as a documented transitive risk under the
feature freeze; revisit when faster-hex updates.

## Cloud-first architecture pass (2026-12-24)

Architecture changed to **cloud-first intelligence with an offline-capable
deterministic core**. R1/local inference is preserved as an optional,
disabled-by-default add-on. Earlier sections above are the 2026-12-23 R1/release
record and remain historical; where they say local R1 is required or default,
this section and [CLOUD_FIRST_ARCHITECTURE.md](CLOUD_FIRST_ARCHITECTURE.md)
supersede them. Nothing was pushed, published, deployed or installed on a
physical phone.

### What is implemented and verified in this pass

| Area | State | Evidence |
|---|---|---|
| Provider kinds and routing | Done | `groq`, `gemini`/`google` (OpenAI-compatible endpoint), `openrouter`, `cerebras`, `openai`, `anthropic`, `xai`, `custom`, `local`; cloud default cost `unknown`; `automatic`/`cost_optimized` cloud-first free→unknown→local and exclude paid; `free_only` only explicit free/loopback; role targets `provider[:model]`/`local:model`; fallback rotation, 429 cooldown, budgets, health, secret/vault refusal preserved. Provider APIs checked 2026-11-19 (see CLOUD_FIRST_ARCHITECTURE for sources). 5 provider unit tests pass. |
| Role-aware Device A gateway + Device B peer | Done | `configured_all(path, role)`, `answer_with_context_role`; `inference.request` accepts validated `role` (invalid → conversation); peer tests 2/2; two-process `cortex_e2e` 2/2 with fixture model. |
| Agents cloud-first | Done | Device B default cloud-first via Device A with deterministic fallback; local Device B chat endpoint gated by `CORTEX_LOCAL_AGENT=1`/local mode; Device A cloud attempts default with deterministic fallback, strict via `JARVIS_CORTEX_AGENT_MODE=model\|cloud`, opt-out `JARVIS_CORTEX_AGENT_CONFIRM=0`; all 8 agent TOMLs allow cloud/auto; reply parser accepts `{tool,arguments}`. |
| Offline deterministic + deferred queue | Preserved, existing tests pass | Memory/facts/graph/keyword, reminders, scheduling, calculations, commands, explicit memory, notifications, predefined workflows; durable jobs queue with expiry/cancel/dedupe/reconfirm; no pretend AI completion. No new live network-disconnect test was added; existing workspace tests cover queue/rules. |
| Setup, dashboard, config examples | Done | `xcore.sh` provider kinds + optional embeddings/voice; `ci/xcore-setup-test.sh` pass incl. Gemini; dashboard provider kind/cost form, cloud-first/free-only text, optional local models; `deploy/cortex/*.env.example`, `release/services.toml`; dashboard `tsc --noEmit` and `next build` pass. |
| Packaging | Done on host | Primary lightweight has no llama binaries/profiles; Cortex lightweight; optional `jarvis-local-inference` add-on has `llama-server`, `llama-embedding`, `profiles/s1.toml`, `fetch-models`, README, licence, no GGUF. Both ABIs built with NDK r26d against pinned engines and passed `ci/release.sh`. Sizes: Primary 7.1 MiB arm64 / 6.1 MiB armv7; Cortex 5.3 / 4.6 MiB; add-on 4.2 / 3.8 MiB. |
| Checks | Pass | `cargo fmt --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace` 230 passed / 0 failed / 4 ignored; `ci/xcore-setup-test.sh`; `ci/release.sh`; no-server `cortex-bench` profiles 11–16 MiB peak RSS (host, not phone). `scripts/check.sh` first run failed only at clippy; the one-line fix was checked with fmt/clippy/tests and the remaining script steps already passed. |
| Docs/installers | Updated | `CLOUD_FIRST_ARCHITECTURE.md`, `ARCHITECTURE`, `DEPLOYMENT_GUIDE`, `A10_FIRST_BOOT`, `REMAINING_LIMITATIONS`, `IMPLEMENTATION_STATE`, `TEST_RESULTS`, `BENCHMARK_RESULTS`, `FINAL_REPORT`, `providers.md`, `SETUP.md`, `README.md`, `device-checklist.md`, `PROGRESS.md`, env examples. |

### Not verified / blockers

- **Live cloud calls:** no authorized provider credentials were available.
  Groq/Gemini/OpenRouter/Cerebras/OpenAI real calls, live quota exhaustion,
  provider switching with real keys and paid/free entitlement checks were not
  run. Fixture/loopback tests only.
- **Physical devices:** no Galaxy A10 or emulator. Both-device install/boot
  without R1, real phone memory (no llama-server), background delivery and
  latency remain unverified.
- **Streaming:** provider SSE not consumed; bounded non-streaming requests with
  capability flag `provider_streaming: true`, `streaming: false`.
- **Real R1 re-run:** cloud-first host not re-tested with real R1 (servers were
  not running after runner reset); prior pass's real R1 results remain
  historical. Optional add-on preserves binaries/profile/fetch-models only.
- **CI workflow:** not executed from this workspace; local NDK build and
  `ci/release.sh` ran instead.

### Android archive SHA-256 (this pass)

The final archive hashes are in `dist/android-SHA256SUMS` and the table below
(recorded after the final packaging run). No push was done.

| Archive | SHA-256 |
|---|---|
| `dist/jarvis-0.1.0-aarch64.tar.zst` | `ef1c2804d5ec9150b46fc9642e21e4f3bc2fd48eb89914ee1f2f1d07ae9b0732` |
| `dist/jarvis-0.1.0-armv7.tar.zst` | `774309f4d597f4e861bc2ed82f940200ca8ac1a06f64e9693f30b4c931646f26` |
| `dist/jarvis-cortex-0.1.0-aarch64.tar.zst` | `517beeb6f6af964e2702d9501c2273e4e157e804db12c5236ba5e75a66e37a25` |
| `dist/jarvis-cortex-0.1.0-armv7.tar.zst` | `48f9c68afddb4266b84ba2e53b9d784189fd77627dc768711f4ce82ab852093d` |
| `dist/jarvis-local-inference-0.1.0-aarch64.tar.zst` | `c6ec382361cc306ca3093b2de3f16acccfe4797a63f2e6849cc684e6b7cb54a2` |
| `dist/jarvis-local-inference-0.1.0-armv7.tar.zst` | `e94a29a7dc9f3d16f7d59039324d1beaa506cfda3716b9e6052eac78300667ba` |

### Exact commit for this pass

- Base: `8108230` (docs/release follow-up on branch
  `freebuff/c21b5b1e858ef4dbc3e69af7`).
- Exact cloud-first code/docs checkpoint commit: `bce0597` (`Make Project X cloud-first with optional local inference`), parent `8108230`. All code, docs, provider tests and release notes are in it.
- This commit-hash entry is a docs-only follow-up on top of `bce0597`; tested code is unchanged. No push was done.
