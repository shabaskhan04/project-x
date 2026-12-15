# Stage 0: Foundation, probe, cross-compile, resource harness

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 3, 4, 5, 15 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** make everything later testable without the phone.

**Deliverables**
1. Cargo workspace, CI, lint (`clippy -D warnings`), formatting, `cargo deny` licence check.
2. `tools/probe.sh` (POSIX sh, runs under `su` or Termux, no dependencies): outputs one JSON with every assumption in Section 4 (ABI, kernel, cgroup, meminfo, zram, SELinux, root type, CPU parts and cluster map, thermal zones, battery nodes, input devices with key capabilities, audio nodes/tools, storage speed, network reachability, mounted filesystems, free space). Must never crash; unknown = `null`.
3. `docs/assumptions.md`: the registry from Section 4 with the *current* status of each (`unverified`).
4. **Cross-compile toolchain:** Android NDK (r26 or newer), `cargo-ndk`, targets `aarch64-linux-android` and `armv7-linux-androideabi`, minimum API level 28 (Android 11 is API 30). A "hello" binary for both, plus a script that builds **llama.cpp, whisper.cpp and the TTS engine** with the NDK toolchain (see Stage 16 for flags).
5. **Emulation harness:** run both ABIs on the laptop via `qemu-user` (aarch64 and arm) or an Android emulator image; used for functional tests only (not speed).
6. **Resource-limit harness (`ci/limits.sh`):** run any test inside a container/cgroup with `--memory=900m`, CPU quota, and read-only root to simulate the A10's budget; report peak RSS. **Replace every (estimate) in Section 5 with a laptop measurement first, then mark it "to be re-measured on device".**
7. `Clock`, `Fs`, `Net`, `Proc`, `Audio` **traits** in `jarvis-core` with real and fake implementations. Everything time-, process-, network- and audio-dependent must go through them so tests are deterministic.

**Acceptance (laptop):** `cargo test` green; both Android targets build; probe script runs on a Linux laptop and in the emulator and emits valid JSON; the limit harness reports RSS for a no-op daemon.

**Deferred device checks:** run `probe.sh` on the A10 and commit the JSON to `docs/probe/a10-<serial>.json`; update `assumptions.md`.

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 1.
