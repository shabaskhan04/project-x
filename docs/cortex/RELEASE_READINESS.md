# Release readiness

Updated: 2026-12-22 (production readiness and completion pass).
Branch: `freebuff/c21b5b1e858ef4dbc3e69af7`. Nothing was pushed, deployed,
published or installed on a physical phone in this pass.

## Verdict

**Host-verified and ready for device/CI validation. Not yet verified on a
physical Galaxy A10 or with live models/providers.** The items below are the
exact gates that separate this branch from a device release.

## Readiness matrix

| Area | State | Evidence |
|---|---|---|
| Gateway concurrency | Done on host | Detached per-request sessions; no global mutex across peer/network calls for file-backed DBs. `tests/concurrency.rs` 7 passed (unresponsive/slow/disconnected peer, background sync, cancel, concurrent chat). |
| Task transitions | Done on host | Conditional SQL status transitions; cooperative cancel for running tasks; orphaned `task_exec` cleared on start. Covered by concurrency tests. |
| Peer deadlines / circuit breaker | Done on host | Per-op bounded Cortex calls; circuit opens and local fallback runs. Covered by concurrency and E2E tests. |
| Agent intelligence | Done on host (deterministic) | All eight built-in agents have deterministic evidence-backed pipelines on Device A. 40 agent scenarios pass in `cortex-eval`. |
| Scoped agent tools | Done on host | New tools registered without shell/vault/files access; `mcp.call` honest error; unknown tools refused. 40 safety scenarios pass. |
| Model routing on Device B | Done on host (config not live-tested) | `CORTEX_MODEL_ENDPOINT`/`CORTEX_EMBED_ENDPOINT` local endpoints, or owner-gated peer inference (`inference.request`/`embedding.request`, daily quota, cancel, secret refusal). Unit tests pass; no live provider/model was called. |
| Free-only routing | Done on host | `free_only` mode added to `providers::MODES`; filters to free or loopback providers. No paid provider is used silently. |
| Large-scale sync | Done on host | Bounded adaptive batches (32→128→8), 1 ms yield per 4 batches, `sync_all` cap raised to 20,000 batches. 100,000-record host run now completes (`complete:true`, 100,000 relationships, 110.17 s sync). |
| Proactive/workflow notifications | Done on host | Durable gateway inbox (`notifications`) with dedupe, vault refusal, Telegram outbox when the owner is paired, `/v1/notifications` + `/v1/notifications/ack` for Android/dashboard, dashboard inbox UI. 40 notification scenarios pass. |
| Intelligence evaluation | Done on host | 200 scenarios, 200 passed, 0 failed (`cortex-eval`). Host-only; no live model. |
| Two-process E2E | Done on host | `cortex_e2e` 2 passed (separate gateway and `cortexd`, mTLS, vault canary, offline fallback, reconnect). |
| Dashboard | Typecheck/build pass; browser unviewed | `/v1/cortex/peer` and notification routes allowlisted; inventory inbox added to the Proactive screen. `npx tsc --noEmit` passed in this pass. Playwright cannot launch (missing `libglib-2.0.so.0`); not viewed in a browser. |
| Android build | CI workflow defined; not run here | `.github/workflows/release-candidates.yml` builds `aarch64-linux-android` and `armv7-linux-androideabi` `jarvis`/`jarvisd`, Linux candidate, and packages artifacts (no release/tag). Local cross-compile of `cortexd` blocked: no NDK / `aarch64-linux-android-clang` in this VM. |
| Physical Galaxy A10 | **Not verified** | No device available. Follow [A10_FIRST_BOOT.md](A10_FIRST_BOOT.md) and `docs/device-checklist.md`. |
| Security tooling | Done on host | `cargo deny check` passed (advisories, bans, licenses, sources). `cargo audit` installed and ran: exit 0, no vulnerabilities for 165 locked crates, 9 allowed warnings (RUSTSEC-2026-0574…0582, transitive). |
| Ignored tests | Investigated | 3 ignored tests are environment-gated, not hidden failures: storage release benchmark (run manually: 1 passed in release with `--ignored`), gateway Stage 14 (needs a local llama-server), voice STT (needs `WHISPER_MODEL` and `whisper-cli`). |

## Release gates before a device release

1. Let CI (or a host with NDK r26d) build and upload the Android artifacts;
   confirm the workflow succeeds and record the run link. Do not treat this
   branch as an Android build until that succeeds.
2. Install on the rooted Galaxy A10 pair using
   [A10_FIRST_BOOT.md](A10_FIRST_BOOT.md); tick the matching items in
   `docs/device-checklist.md`.
3. Verify on device: boot survival, paired mTLS, offline Device A behaviour,
   vault canary absence, notification display/read/ack, and the 24-hour soak
   plus battery/thermal measurements.
4. Run one live model/provider check on Device A (or local model on Device B)
   and record real latency and output; keep deterministic pipelines as the
   default.
5. Review the 9 `cargo audit` warnings (transitive unsound/race advisories in
   the lockfile); accept or upgrade as owner policy requires, and keep the
   CI security check green.
6. Run `scripts/check.sh` end to end on a prepared host and attach the log.
7. Review `docs/cortex/REMAINING_LIMITATIONS.md` and get owner sign-off for the
   known gaps (no drag-and-drop workflow canvas, UTC-only schedules, uninstall
   script deletes Cortex data unless copied aside).

## Known gaps that remain limitations

- No physical device verification, no real model/provider call, no browser
  interaction test in this environment.
- Dashboard workflow builder is a validated JSON editor, not a visual
  drag-and-drop canvas.
- Schedules and proactive quiet hours use UTC.
- Android client must poll `/v1/notifications` and call `/v1/notifications/ack`;
  this repository provides the contract and route but the on-phone UI flow is
  unverified.
- Full `scripts/check.sh` was not run end to end here; `cargo audit` exits 0
  with 9 transitive warnings (see `TEST_RESULTS.md`).
- Local NDK build of `cortexd` was not produced here; rely on the CI workflow
  and verify the artifact before install.

## Commands used for the host verdict

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --no-fail-fast
cargo test -p jarvis-gateway --test cortex_e2e
cargo run -p jarvis-gateway --bin cortex-eval
cargo deny check
cd dashboard && npx tsc --noEmit
```

See `TEST_RESULTS.md` for the recorded pass/fail output and
`INTELLIGENCE_EVALUATION.md` for the 200-scenario result.
