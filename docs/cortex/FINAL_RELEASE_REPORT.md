# Project X V1 Final Release Report

Date: 2026-12-24 (updated 2026-12-25 for Release Candidate 1)
Release candidate: `v1.0.0-rc.1` (prerelease, not a stable production release)
Merged main commit: `fa8f98c51fe256cfed5ad1c0f18061518a7b0727`
(PR #11 merged the Android deployment fixes into `main`. The RC1 tag points to
the release documentation merge commit on `main`; the source Git bundle inside
`project-x-v1.0.0-rc.1.tar.gz` is created from that tagged commit.)
Release source base commit: `4158761a1df7bb79cb92270e011bf9c618f4a0d2`
(Release engineering changes were made on checkpoint commits on top of that
base and merged to `main`.)

This report separates host-tested results, simulated/fixture results, live
provider results (none) and physical-device results (none).

## 1. Build environment restored for this pass

- Rust stable 1.101.0 with `clippy` and `rustfmt`; Android targets
  `aarch64-linux-android` and `armv7-linux-androideabi`.
- `cargo-ndk`, `cargo-deny`, `cargo-audit` installed with
  `cargo install --locked`.
- CMake 4.5.1, Android NDK r26d (Pkg.Revision 26.3.11579264).
- Native engines built with `tools/build-engines.sh` from the pinned sources
  in `tools/sources.sha256`: `llama.cpp` (`llama-server`, `llama-embedding`),
  `whisper.cpp` (`whisper-cli`) and `espeak-ng` for `arm64-v8a` and
  `armeabi-v7a`; host `espeak-ng-data` copied from the host build.
- Android release build used the same explicit NDK clang/ar/linker variables
  and `cargo build --release --locked --target <target> -p jarvis-gateway
  -p jarvis-services -p jarvis-cortex --bin jarvis --bin jarvisd --bin cortexd
  --bin cortex-bench` as `.github/workflows/release-candidates.yml`.

## 2. Release engineering changes on top of `4158761`

1. Added BYOK policy tests (no feature change):
   - `providers::tests::byok_policy_free_paid_unknown_models_and_persistence`:
     default routing is `automatic`; free providers are selectable; paid
     providers need explicit owner authorization and are excluded from
     `automatic`; unknown-cost providers need owner creation/enable; the
     optional `free_only` mode skips unknown and paid; model selection
     persists after reopening the database; role overrides select the exact
     provider and model; re-enabling an unknown provider requires an owner
     edit.
   - `cloud::runtime::live_tests::automatic_never_falls_back_to_an_explicit_paid_provider`:
     an `automatic` worker request never reaches an enabled paid provider.
   - `host::tests::agent_specific_model_overrides_map_to_provider_roles`:
     agent-specific model overrides map to the right provider roles.
2. Bug fix found by the BYOK test: `set_routing`/`load_routing` rejected
   `provider:model` and `local:model` role values even though `role_target`
   and the docs accept them. Added `safe_role_value` validation (provider
   name plus bounded model text). Role model overrides now save and load.
3. Bug fix found by the mobile browser test: on narrow screens the dashboard
   flex container did not stack, so the main column had zero width and all
   content was hidden on a phone viewport. Added `flex-col lg:flex-row` in
   `dashboard/app/dashboard.tsx`.
4. Added `docs/cortex/PAIRING.md` and `ci/unified-install-test.sh`.

## 3. Implementation status

| Area | Status | Notes |
| --- | --- | --- |
| One repo, two runtimes, separate packages | Preserved / host-tested | X Core (`jarvisd`) and X Cortex (`cortexd`) remain independent; Core works without Cortex. |
| BYOK provider architecture | Implemented / host-tested | Groq, Gemini, OpenRouter, OpenAI, Anthropic, Cerebras, xAI, custom OpenAI-compatible, optional local. Sealed keys; no key-format cost inference; optional daily token/cost and per-call limits (`0` = unlimited). Monthly limits are not implemented. |
| Role-first setup wizard | Implemented / syntax-tested | `tools/setup-wizard.sh`: Primary vs Secondary first; Primary covers hardware, owner profile, provider discovery/manual model/skip/optional authorized test, intelligence overrides, handoff to service setup, optional systemd startup, doctor + verify-cloud. Secondary covers hardware, device/network/storage/profile/graph/agent/workflow settings, Ed25519 identity generation, pairing checklist, optional install, connectivity test; no cloud credentials requested. |
| Unified dashboard | Implemented / build-tested + Playwright direct test (desktop and mobile) | Next.js 16 dashboard with Overview, Assistant, Intelligence, Agents, Automation, Infrastructure, Settings; Devices page; streaming Chat with Cancel. |
| Incremental streaming | Implemented / host-tested | Gateway `POST /v1/chat/stream` (SSE `chunk`/`done`/`error`), incremental provider parsing (OpenAI/Anthropic), bounded buffers, cancellation, same-request non-streaming fallback. Agent/tool jobs stay non-streaming; failed billable requests are not retried. |
| Unified device management | Implemented / host-tested | `GET/POST /v1/devices`, RSS telemetry, both devices shown individually, honest `null` values, stale caching, rename/diagnostics/pause/resume/sync/rebuild graph/logs/reconnect. Restart service, resource profile and remove trusted device return honest `supported:false`. |
| Cloud-first intelligence | Preserved / host-tested | Device A controls provider selection/keys; Device B requests inference through paired mTLS; R1 disabled by default and not required. |
| Offline deterministic mode | Preserved / host-tested | Rules, memory, reminders, calculations, queue with expiry/cancel/dedupe/priority and deterministic workflows remain. |
| Resource optimization | Preserved / not benchmarked | No new device benchmarks were measured in this pass. |
| Diagnostics CLI | Implemented / host-tested | `verify-cloud`, `nodes status`, `nodes test`, `agents`, `workflows`, `sync status`, `check`; existing commands kept. |
| Final packages | Built and verified | Six Android archives built from this source, packaged by `tools/package.py`, verified by `ci/release.sh`, and installer-tested by `ci/unified-install-test.sh`. |
| Documentation | Updated | See section 9. |

## 4. Verification results

### Rust and CI checks (host-tested)

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | PASS (exit 0) |
| `cargo clippy --workspace --all-targets -- -D warnings` | PASS (exit 0) |
| `cargo test --workspace --no-fail-fast` | PASS (exit 0): **235 passed, 0 failed, 4 ignored** |
| `cargo deny check` | PASS: `advisories ok, bans ok, licenses ok, sources ok` |
| `cargo audit` | PASS (exit 0; no vulnerabilities, 9 allowed warnings) |
| `bash scripts/check.sh` | PASS (`ALL CHECKS PASSED`, canary leak check clean) |
| `bash ci/release.sh` | PASS (all six archives: SHA256SUMS, manifest, ELF machine, size limits, no `.gguf`, Primary excludes llama binaries/profiles) |
| `bash ci/unified-install-test.sh` | PASS (`unified install tests passed`: both ABIs, primary/cortex/local add-on selection, checksum verification, checksum mismatch fails closed) |
| `bash -n xcore.sh tools/setup-wizard.sh` and `sh -n tools/unified-install.sh ci/unified-install-test.sh` | PASS |
| `python3 -m py_compile tools/package.py` | PASS |

Ignored tests (4, unchanged environment-gated tests): `tests::stage14_router`
(needs local Stage 14 llama-server), `r1_live_model_and_distributed_device_b`,
`retrieval::tests::scan` (release benchmark), `tests::real_wer` (needs
`WHISPER_MODEL`).

### Dashboard and browser tests

| Check | Result |
| --- | --- |
| `cd dashboard && npm ci` | PASS (exit 0, 0 vulnerabilities) |
| `cd dashboard && npm run build` | PASS (exit 0, Next.js 16 production build, TypeScript pass) |
| Playwright `direct.spec.ts`, desktop (Desktop Chrome) and mobile (Pixel 5) | PASS: 2 passed (exit 0) against a real temporary gateway, SQLite database, Next.js server and local Supabase-compatible auth fixture |
| Playwright `dashboard.spec.ts` | **NOT RUN**: needs `/usr/bin/chromium`, `.env.fixture` from `setup.mjs` and a local Supabase/Docker fixture that this VM does not have |

Browser run environment: headless Chromium from the Playwright cache with
extracted shared libraries on `LD_LIBRARY_PATH`. Chromium first crashed on
font fallback because the VM has no fontconfig; a temporary fontconfig file
pointing at extracted DejaVu fonts fixed that. A temporary Playwright config
(not committed, removed after the run) added `--no-sandbox
--disable-dev-shm-usage` and the two viewport projects. The mobile run found
the responsive layout bug fixed in section 2.

### Live provider and hardware results

- **Live providers: NOT RUN.** No owner API credentials were present. No live
  conversation, structured output, tool calling, streaming, embedding or real
  429 check was executed. `verify-cloud --authorize` is implemented but not
  executed against a live provider here.
- **Physical Galaxy A10: NOT RUN.** Primary/Cortex boot services, real mutual
  TLS pairing, telemetry accuracy, streaming latency on device, offline queue
  recovery, battery/thermal behavior and physical install/rollback remain
  hardware checks.
- **Simulated/fixture results:** Rust tests use fake providers, fake transport
  and local fixture servers; the Playwright direct test uses a real gateway
  process with a local auth fixture. They are host-tested, not live.

## 5. BYOK policy results and remaining restrictions

Policy proven by the new tests:

- A free provider is selectable.
- A paid provider is selectable only when the owner authorizes it explicitly
  (`cloud_preferred`, `quality_optimized` or `manual`); `automatic` and
  `cost_optimized` never route to it and the runtime worker does not fall back
  to it.
- An unknown-cost provider requires owner creation, an owner edit to enable it
  and a stored key; every cloud kind defaults to `unknown`.
- `free_only` is optional and skips unknown-cost and paid providers.
- Model selection and routing mode persist after reopening the database.
- Agent-specific role overrides (`provider:model`) select the exact provider
  and model; they save and load after the validation fix.
- Installation works without R1/local inference; no GGUF is shipped and
  `automatic` does not start a local model.

Remaining policy restrictions:

- Monthly spending limits are not implemented. Only optional daily token,
  daily cost and per-call cost limits exist (`0` = unlimited).
- `automatic`/`cost_optimized` never reach an explicitly paid provider even as
  fallback; paid routing needs an explicit owner mode.
- `free_only` skips unknown-cost providers.
- Sensitive data is never sent to a cloud provider.
- Failed billable requests are not retried on other providers.
- Embeddings/STT/TTS are not part of the chat chain.
- R1/local inference stays optional and is not started by default.

## 6. Packages and release artifact

Android archives built from the final source (in `dist/`, in the published
release assets, and in `project-x-v1.0.0-rc.1.tar.gz`):

- Primary: `jarvis-0.1.0-aarch64.tar.zst`, `jarvis-0.1.0-armv7.tar.zst`
- Cortex: `jarvis-cortex-0.1.0-aarch64.tar.zst`, `jarvis-cortex-0.1.0-armv7.tar.zst`
- Optional local inference: `jarvis-local-inference-0.1.0-aarch64.tar.zst`,
  `jarvis-local-inference-0.1.0-armv7.tar.zst`

Final release SHA-256 values are published in the `SHA256SUMS` release asset
for `v1.0.0-rc.1` and at the root of `project-x-v1.0.0-rc.1.tar.gz`.

Release bundle layout:

```
project-x-v1.0.0-rc.1/
  README.md
  INSTALLATION.md
  TESTING_GUIDE.md
  unified-install.sh
  setup-wizard.sh
  android/                    six archives
  linux/                      Linux x86_64 Primary archive + SHA256SUMS
  docs/cortex/                setup, dashboard, provider, pairing, device, report docs
  deploy/cortex/              env examples
  source/project-x-v1.0.0-rc.1-source.bundle
  SHA256SUMS
```

## 7. Installation and pairing commands

### From the release archive on a rooted Android device

```sh
# On the device, after copying android/ and SHA256SUMS to one directory:
sha256sum -c SHA256SUMS
su -c 'sh unified-install.sh --role primary --archive-dir <dir>'
su -c 'sh unified-install.sh --role cortex --archive-dir <dir>'
su -c 'sh unified-install.sh --role primary --with-local --archive-dir <dir>'  # optional add-on
su -c 'sh /data/adb/jarvis/current/setup-wizard.sh'        # choose 1) X Core - Primary
su -c 'sh /data/adb/jarvis-cortex/setup-wizard.sh'         # choose 2) X Cortex - Secondary
su -c 'sh unified-install.sh --role primary --action upgrade'
su -c 'sh unified-install.sh --role primary --action rollback'
su -c 'sh unified-install.sh --role primary --action uninstall'
```

### Primary (Linux host)

```sh
bash tools/setup-wizard.sh          # choose 1) X Core - Primary
xcore doctor
xcore verify-cloud                  # non-billable auth/model checks
xcore verify-cloud --authorize      # optional synthetic inference checks
```

### Pairing (mutual TLS, private LAN or Tailscale; no Funnel)

See [PAIRING.md](PAIRING.md):

```sh
cortexd nodes pair <primary-private-ip>:9844
cortexd nodes test <cortex-private-ip>:9844
xcore nodes test
xcore nodes status
```

Details: [PRIMARY_INSTALLATION.md](PRIMARY_INSTALLATION.md),
[CORTEX_INSTALLATION.md](CORTEX_INSTALLATION.md), [PAIRING.md](PAIRING.md).

## 8. Dashboard deployment

```sh
cd dashboard
npm ci
npx tsc --noEmit
npm run build
npm start
```

Vercel: root directory `dashboard`; server-side environment variables
`SUPABASE_URL`, `SUPABASE_ANON_KEY`, `OWNER_ID`, `JARVIS_GATEWAY_URL`,
`JARVIS_GATEWAY_TOKEN`. Direct mode uses the gateway token server-side only;
relay mode remains available without a public gateway URL. See
[UNIFIED_DASHBOARD.md](UNIFIED_DASHBOARD.md).

## 9. Documentation created/updated

- `docs/cortex/FINAL_RELEASE_REPORT.md` (this file)
- `docs/cortex/PAIRING.md` (new)
- `docs/cortex/PRIMARY_INSTALLATION.md`
- `docs/cortex/CORTEX_INSTALLATION.md`
- `docs/cortex/UNIFIED_DASHBOARD.md`
- `docs/cortex/PROVIDER_CONFIGURATION.md`
- `docs/cortex/DEVICE_MANAGEMENT.md`
- `docs/cortex/A10_FIRST_BOOT.md`
- `docs/cortex/REMAINING_LIMITATIONS.md`
- `docs/openapi.json`
- `docs/PROGRESS.md`

## 10. Remaining physical hardware checks

1. Install Primary and Cortex on separate rooted Galaxy A10 devices; verify
   archive checksums on device, boot service start, independent
   shutdown/recovery, upgrade and rollback.
2. Pair both devices over Wi-Fi and over Tailscale; confirm mutual TLS accepts
   exchanged pins and rejects changed/missing `peer.der`; confirm no Funnel.
3. Confirm both devices appear in the dashboard Devices page with correct
   attribution, stale behavior and telemetry values.
4. Verify streaming chat first-token latency, cancel, network interruption and
   non-streaming fallback on the physical network.
5. Verify provider/model persistence and owner-selected free/paid providers on
   device; verify unauthorized fallback is rejected; run authorized
   `verify-cloud` against real provider accounts.
6. Verify memory/conversations survive provider and model changes; agent runs
   use selected models; local inference stays off unless enabled.
7. Verify offline deterministic mode and deferred queue recovery after
   reconnection; measure RAM, idle CPU, battery and thermal behavior on both
   2 GB devices.
8. Run Playwright `dashboard.spec.ts` (remote relay path) with Chromium, a
   local Supabase fixture and `.env.fixture`; run Lighthouse preview checks.
9. Remove/rotate provider credentials and verify sealed keys, vault canary and
   sanitized logs on the physical devices.
10. Run the dashboard on a real phone browser over the private network and
    check the new mobile stacked layout on device.

## 11. Android deployment fix pass (2026-12-25, fix branch)

Base: merged `main` commit `65ddec5295a1101aa58b8299ae4b9b90ac6975ae`.
This pass was reviewed in PR #11 and merged to `main` as
`fa8f98c51fe256cfed5ad1c0f18061518a7b0727` on 2026-12-25.

### Issues fixed

1. `tools/setup-wizard.sh` and `scripts/cortex-android-install.sh` were Bash
   scripts invoked with `sh` on Android. Both are now POSIX `sh`, so they run
   with Android `/system/bin/sh` (`mksh`), dash and bash. The wizard no longer
   uses `[[`, arrays, `%q`, `read -p`, `read -s`, process substitution or
   `${var^^}`.
2. `tools/unified-install.sh` printed a wizard path inside a temporary
   directory removed on exit. It now prints permanent paths:
   `/data/adb/jarvis/current/setup-wizard.sh` and
   `/data/adb/jarvis-cortex/setup-wizard.sh`.
3. The Cortex installer did not copy the wizard into the prefix. Both roles
   now keep the wizard after install, upgrade and rollback (Primary in every
   `release-*` directory; Cortex copied into `$CORTEX_PREFIX` with
   `start-cortex.sh` and `scripts/cortex-android-install.sh`).
4. The Primary packaged wizard required a repository-relative `xcore.sh`. In
   an installed package it now configures the installed gateway through the
   installed `jarvis` CLI (`providers add`, `routing set`, `cloud on`,
   `doctor`, `verify-cloud`) and writes the owner profile; no source checkout
   is needed. A source checkout still hands off to `xcore.sh setup`.
5. Android tool and path checks: `unified-install.sh` checks required commands
   (`sh`, `zstd`/`tar --zstd`, `tar`, `sha256sum`, `awk`, `sed`, `mktemp`, `cp`,
   `mv`, `chmod`, `ln`, `cat`, `rm`, `id`, `timeout`, `cut`, `stat`), extracts
   zstd archives with a clear error when `zstd` is missing, and supports
   `--primary-root`, `--cortex-prefix` and `--boot-dir`. Scripts no longer use
   `install(1)` or `mv -T`; symlink switches use `rm -f` plus `ln -s`.
6. `ci/unified-install-test.sh` now runs actual install/config/upgrade/
   rollback/restart/uninstall tests for both roles in isolated temporary
   roots (both ABIs), with checksum mismatch, invalid role, missing archive
   and non-root fail-closed cases. No dry-run is used for the lifecycle tests.
7. Research production web search is verified by host tests and documented in
   `TOOL_EXECUTION.md`: Device A runs `web.search` (`https` or loopback) and
   `web.read`; Device B runs `web.search` through a loopback proxy only and
   has no `web.read`; chat research falls back from Device B to Device A.
8. Negative tests added: `invalid_role_overrides_are_rejected`,
   `unauthorized_provider_fallbacks_are_never_selected` and
   `automatic_and_free_only_never_call_an_unauthorized_provider`.
9. Cortex environment values were not propagated to the child process: the
   generated boot script sourced `cortex.env` without exporting the values.
   It now reads an allowlisted set of `CORTEX_*` keys, validates each value
   (address, numbers, mode, paths, endpoints, model names), and runs
   `export "$key=$unq"` before `exec cortexd` (no `eval`).
   `tools/setup-wizard.sh` rejects single quotes and newlines in Cortex
   values, validates each input, and writes every value single-quoted.
   `ci/unified-install-test.sh` asserts that the stub child records inherited
   `CORTEX_INFERENCE_PEER`, `CORTEX_IDENTITY_DIR`, `CORTEX_AGENT_MODE`,
   `CORTEX_GRAPH_DEPTH`, `CORTEX_RESERVE_MB` and `CORTEX_HEAVY_CONCURRENCY`
   after first start and after restart. A tampered injection line must be
   rejected and must not create a marker file or start the stub.
10. `ci/unified-install-test.sh` now runs the full lifecycle (install,
    configure, upgrade, rollback, restart, environment propagation, data
    preservation and uninstall) for both Primary and Cortex in isolated
    temporary roots for both ARM64 (`arm64-v8a`/`aarch64`) and ARMv7
    (`armeabi-v7a`/`armv7l`), with ARMv7 v2 fixture packages.

### Verification on this pass

- `cargo fmt --all -- --check`: pass.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: pass.
- `cargo test --workspace --locked --no-fail-fast`: 240 passed, 0 failed,
  4 ignored.
- `bash scripts/check.sh`: `ALL CHECKS PASSED` (format, clippy, workspace
  tests, probe, setup-all, models, NDK, `cargo deny check licenses`, canary
  grep: no leaks). `cargo audit` reported only the existing 9 allowed
  warnings in `heapless 0.8.0` (pulled by a dependency); no new advisory.
- `sh -n` and `bash -n`: pass for all changed shell scripts.
- `sh ci/unified-install-test.sh`: `unified install tests passed` (actual
  lifecycle for both roles and both ABIs in isolated temp roots, including
  Cortex inherited-environment assertions on first start and restart and a
  rejected tampered environment file).
- `bash ci/xcore-setup-test.sh`: `xcore setup tests passed`.
- `bash ci/release.sh`: pass on all six rebuilt archives; the release check
  now also requires `setup-wizard.sh` and `unified-install.sh` in each
  archive and a `#!/system/bin/sh` wizard header.
- Dashboard: `npm ci` and `npm run build` pass. Playwright was not rerun in
  this pass (no UI change).

Archive checksums from the fix-pass verification run (`dist/SHA256SUMS` at that
point; the final published RC1 checksums are in the release `SHA256SUMS` asset):

```text
0b1d40c0cd4385db74b28f492dc3ba3c1a878a1c0a5f6b7e196b0fa42faa08bb  jarvis-0.1.0-aarch64.tar.zst
e5030d4fbe7615693d3cad13795a9029710ac6cf84c3383d5a1502cf3efcb5a2  jarvis-0.1.0-armv7.tar.zst
659fd36b6db62fd1c4ed84d45e9a41fe55d7788b0e9ee5cae6f70dd60f4b7831  jarvis-cortex-0.1.0-aarch64.tar.zst
ba200ecda29be73fc11937f869a2787b7a2e3405a1b4a00b43cd08762e0eb472  jarvis-cortex-0.1.0-armv7.tar.zst
27a2563b65fa44d0456c3001b2fe9596102015b3b1a91900baa49ed73654bfe2  jarvis-local-inference-0.1.0-aarch64.tar.zst
c717e2de185a3995dbc8741f31c9ae0c95c941deab429d644c14f0286c59395e  jarvis-local-inference-0.1.0-armv7.tar.zst
```

### Remaining hardware-dependent checks

- Physical Galaxy A10 install, first boot, Magisk `service.d` execution,
  SELinux policy, vendor toybox behavior and `zstd` availability on the target
  ROM.
- Two-device mTLS pairing, telemetry, streaming latency and battery/thermal
  behavior on hardware.
- Live third-party `JARVIS_WEB_SEARCH_URL` endpoint and phone networking;
  live cloud providers and authorized `verify-cloud`; a physical dashboard
  browser check.
- Real `cortexd`/`jarvis` binaries on Android; the lifecycle tests use stub
  binaries with the real installers, wizard and boot scripts.

## 12. Release Candidate 1 publication pass (2026-12-25)

Merged `main` commit: `fa8f98c51fe256cfed5ad1c0f18061518a7b0727`.

RC1 documentation and packaging changes were made on a separate release
branch, checked by CI, and merged to `main`. The `v1.0.0-rc.1` prerelease tag
points to that merged commit. Release binaries were rebuilt from the tagged
commit tree.

- **Tag and release:** `v1.0.0-rc.1` — "Project X V1 — Release Candidate 1",
  published as a GitHub prerelease. The earlier `v0.1.0` release was preserved.
- **Linux x86_64 package:** `jarvis-0.1.0-linux-x86_64.tar.zst` built with
  `tools/package-linux.sh`; clean package install verified with offline chat
  (`calculate 24 * 7` -> `168`).
- **Android packages:** all six ARM64/ARMv7 archives rebuilt and verified with
  `ci/release.sh`.
- **Release bundle:** `project-x-v1.0.0-rc.1.tar.gz` contains all packages,
  installers, wizard, documentation, provider examples, `SHA256SUMS` and a
  source Git bundle.
- **Documentation:** rewrote `README.md` for the cloud-first architecture;
  added `docs/INSTALLATION.md`, `docs/TESTING_GUIDE.md` (37 realistic tests
  with expected behavior) and `docs/RELEASE_NOTES_v1.0.0-rc.1.md`.
- **Checks:** release checks passed (format, clippy, workspace tests, probe,
  setup-all, model integrity, NDK, cargo deny licenses, canary scan, cargo
  audit review, `ci/release.sh`, `ci/unified-install-test.sh`, and Linux
  installer test). No live provider, Telegram, Supabase, Google or web-search
  call was made. No physical Galaxy A10 test was run.
- **Hardware-dependent limitations remain** as listed in section 10 and in
  [REMAINING_LIMITATIONS.md](REMAINING_LIMITATIONS.md).
