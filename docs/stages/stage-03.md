# Stage 3: Time, reminders, schedules, outbox

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 7, 9 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** deterministic "plain code does dates" layer.

**Deliverables:** English time-phrase parser (today/tomorrow/weekday/next/in N units/at 6pm/noon/every weekday at 9/first of the month/etc.) returning absolute instants and recurrence, relative to an injected `Clock` and timezone; cron parser with next-run computation (DST-safe); scheduler loop that fires **exactly once** across restarts; outbox with retry/backoff and idempotency keys; local notification sink (Stage 10 provides the Android implementation; here a trait).

**Details**
- Timezone from config, else Android `persist.sys.timezone`, else UTC; handle DST jumps in both directions.
- The scheduler sleeps until the next due time using a monotonic timer plus a periodic wall-clock re-check (phone time can change when the network sets it).
- Missed reminders (device off) fire on boot with a "missed" marker, in order.
- Delivery policy: notification + Telegram (if online) + optional TTS; each delivery is its own outbox row so a failed channel does not duplicate the others.

**Acceptance:** 300+ table-driven parser cases; cron next-run tests including DST; fire-exactly-once test with simulated restarts; clock-jump tests; outbox exactly-once with a flaky fake network.

**Device checks:** real notification appears; reminder fires with screen off for 8 hours; correctness after the phone gets NTP time.

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 4.
