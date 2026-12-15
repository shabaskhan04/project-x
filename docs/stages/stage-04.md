# Stage 4: Service manager and resource governor

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 5, 6 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** "start only what's needed, kill what isn't, bring it back fast".

**Deliverables:** `ServiceManager` with a state machine per service (`Cold → Starting → Warm → Idle → Stopping`), health checks, restart with backoff, warm TTLs, **preload hints**, admission control, LRU eviction, and the `ResourceGovernor`.

**Details**
- **Service spec** (TOML): command, args, env, port/unix socket, readiness probe, expected RSS, warm TTL, priority, `oom_score_adj`, CPU affinity mask, whether it may be offloaded.
- **Admission control:** before starting S, require `MemAvailable − reserve ≥ 1.2 × S.rss_estimate`. If not: evict idle services by LRU; if still short: *degrade* (use a lower tier, shorter context, or reject politely). Never start a service that would push the device into swap thrash.
- **Preload hints:** pressing the hardware button pre-starts STT; receiving a Telegram voice note pre-starts STT; a transcript pre-starts the chat LLM while retrieval runs; a reply pre-starts TTS. Hints are cancelled if unused for N seconds.
- **mmap fast restart:** run `llama-server` with `--mmap` (default) and **do not use `--mlock`** on this device; killing the process leaves weights in the page cache. Optionally keep a tiny `madvise(WILLNEED)` helper to re-warm pages.
- **Memory signals:** `/proc/meminfo` (`MemAvailable`, `SwapFree`), `/proc/vmstat` (`pgscan*`, `allocstall`) for pressure on kernels without PSI; poll every 1 s when a heavy service is up, every 10 s otherwise.
- **Protection (root only):** write `-900` to `jarvisd`'s `oom_score_adj`, `0..300` to children; handle custom kernels with simple-LMK (probe A2) by keeping `jarvisd` tiny and respawnable by a Magisk `service.d` watchdog.
- **Thermal/battery:** throttle thread counts or defer background jobs (embedding, consolidation, sync, ingestion) when temperature is above threshold or battery < 20% and not charging.
- **Watchdog:** every child must answer a health probe; a hung child gets SIGTERM then SIGKILL; `jarvisd` itself pings a systemless watchdog script that restarts it.
- **Model clients:** `LlmClient` (chat, embeddings, grammar/JSON-schema, per-request LoRA scales, streaming, probabilities), `SttClient`, `TtsClient`; each has a **mock server** for tests.

**Acceptance:** simulated memory-pressure scenarios (fake `/proc/meminfo`): correct admit/evict/degrade; kill-a-child chaos tests (service restarts, requests retried once, user gets a sane message); warm-TTL tests with a fake clock; no zombie processes; governor overhead (CPU/RSS of `jarvisd` itself) within budget.

**Device checks:** cold-start and warm-start latency of each service; whether `oom_score_adj` writes succeed; behaviour under the owner's actual kernel LMK; max sustained token rate before thermal throttle.

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 5.
