# Stage 1: Storage core

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 7 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** the second brain, correct and durable.

**Deliverables:** migrations for Section 7; repositories for messages, chunks, facts, vault, reminders, schedules, outbox, jobs, pack entries; `oplog` triggers; `export`, `purge`, `forget`; backup-safe `VACUUM INTO` snapshot.

**Details**
- Fact **supersede:** writing `(subject,key)` with a different value creates a new live row and sets `superseded_by` on the old one; same value only refreshes confidence/time. Keep history. `what changed` queries read history.
- Synonym/normalisation table for keys and subjects (`my brother` → `brother`).
- Vault repository enforces: unique normalised label, alias normalisation, `value_sha256` check on every read, value never logged (a `Secret<T>` wrapper whose `Debug`/`Display` prints `***`).
- `forget` removes message-log lines containing the forgotten text (substring match on normalised text) and emits `del` ops.
- Crash safety: all multi-row writes in one transaction; test by killing the process mid-write.

**Acceptance:** property tests (random write/supersede/forget sequences preserve invariants); crash-injection test (kill -9 during writes, DB opens and is consistent); canary-secret test (a vault value never appears in logs, messages, oplog payload plain text for non-vault tables, or `Debug` output); migration up-from-empty and idempotence; export→purge→import round trip is byte-identical.

**Device checks:** DB on real eMMC with WAL; measure write latency and page-cache behaviour; run a power-loss test (pull battery is impossible; use `su -c reboot -p` mid-write loop).

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 2.
