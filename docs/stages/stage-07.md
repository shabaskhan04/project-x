# Stage 7: Voice (button + Telegram voice notes)

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 5, 6 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** speak and listen, offline-capable.

**Deliverables**
- **Hardware button:** read `/dev/input/event*` (evdev) for a configurable key (default: long-press volume-down, ≥ 700 ms) via a root helper; modes: *press-and-hold to talk* and *tap to start/tap to stop*; audible/haptic cue (vibrate via `cmd vibrator` or `/sys/class/timed_output`, whichever probe finds).
- **Capture:** abstraction `AudioIn` with backends `tinycap` (16 kHz mono s16), Termux:API recorder, and "none". Fixed max length (default 30 s), simple energy-based end-pointing.
- **STT:** `SttClient` over whisper.cpp (run-to-completion per utterance, `--threads` from the governor), with a **cloud STT** backend when online and allowed; VAD trimming; transcript confidence → "Did you say …?" confirmation for destructive intents.
- **TTS:** `TtsClient` with backends `espeak-ng` (guaranteed), `piper` (if built), `cloud`; text normaliser (numbers, dates, units, URLs, acronyms) so speech is natural; sentence streaming so playback starts early.
- **Playback:** `AudioOut` with `tinyplay`, Termux:API, Android `cmd media` fallbacks.
- **Telegram voice notes:** download OGG/Opus → decode (libopus) → resample to 16 kHz mono → STT; replies are text plus an optional Opus voice note produced by TTS and encoded to OGG/Opus.
- **Pipeline orchestration:** STT → brain → TTS with the sequential-service rule of Section 5; barge-in: pressing the button stops playback.
- **Speaking secrets** only after an explicit spoken confirmation, and never over a Telegram voice note.

**Acceptance:** golden WAV fixtures (clean and noisy) through STT with a fake and a real small model on the laptop (word-error-rate recorded, not gated); OGG/Opus round-trip tests; evdev parser tests from recorded `getevent` traces; TTS text-normaliser table tests; pipeline timing test with mocked engines; no overlap of heavy services (asserted by the governor).

**Device checks:** correct input device and key codes; microphone gain and sample rate; whisper real-time factor on the A53/A73 cores; whether `tinyplay`/Termux playback works with the owner's audio HAL; latency button→first spoken word.

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 8.
