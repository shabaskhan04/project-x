# Stage 16: Packaging, hardening, soak, acceptance

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 5, 15, 20 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** a single reproducible release that the owner can install and verify on the A10.

**Deliverables**
- **Reproducible build script** `./build-release.sh` producing `dist/jarvis-<version>-<abi>.tar.zst` for aarch64 and armv7, each with: `jarvisd`, `jarvis` CLI, `llama-server`, embedding binary, `whisper` binary, TTS engine(s), `manifest.json` (SHA-256 of every file), `profiles/`, `prompts/`, `packs/`, install scripts, and `docs/`. A small `fetch-models` step downloads models with **resume + SHA-256 verification** (models are not bundled in the archive).
- **Native build flags (starting point, verify on laptop with the emulator):**
  - llama.cpp/whisper.cpp via NDK CMake: `-DANDROID_PLATFORM=android-28`, `-DANDROID_ABI=arm64-v8a` (or `armeabi-v7a` with NEON), `-DGGML_NATIVE=OFF`, `-DCMAKE_BUILD_TYPE=Release`, CPU arch target **ARMv8.0 only** (no `+dotprod`, no `+fp16`, no `+i8mm`), OpenMP off (use the library's own threading), no GPU backends, `-DLLAMA_CURL=OFF`, static libs where possible.
  - Pick quantisation for ARMv8.0 by **measurement** (Q4_K_M vs Q4_0 vs Q5_K_M), not by assumption.
- **Installer** (`install.sh`, idempotent, runs from `adb shell su` or Termux): copies to `/data/adb/jarvis` (fallback `/data/local/jarvis`), selects the ABI from the probe, writes config, installs a **Magisk `service.d` boot script** and optional Magisk module zip, whitelists the app/battery optimisation where needed, takes a **partial wakelock** only while work is pending, runs `jarvis doctor` and `jarvis selftest`. `uninstall.sh` with `--purge`.
- **Doctor:** prints a green/amber/red report for every assumption (A1–A14), every capability (voice, Telegram, cloud, Supabase, cluster), and a fix hint for each failure.
- **Soak and chaos suite (laptop, constrained):** 24 h run with random service kills, network flaps, clock jumps, low-memory events, and 10k mixed messages; zero data loss, zero duplicate reminders, no unbounded memory growth (RSS slope test), log size bounded.
- **Binary/RSS regression gates:** `jarvisd` stripped size and idle RSS must not exceed the Section 5 budget.
- **Supply chain:** `cargo audit`, pinned versions, checksums for every downloaded model/binary, SBOM output.
- **Documentation:** `docs/OPERATIONS.md` (install, update, rollback, backup/restore, adding an adapter, rotating tokens, replacing a dead node), `docs/SECURITY.md`, `docs/device-checklist.md` (Section 20).

**Acceptance:** both ABI archives build from a clean checkout with one command; installer works in the emulator; soak suite passes; all earlier stages' acceptance tests pass in the release configuration.

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 17.
