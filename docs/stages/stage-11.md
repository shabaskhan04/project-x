# Stage 11: Cluster (node B as an invisible extension)

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 6, 14 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** one logical assistant across two phones.

**Deliverables**
- **Discovery & pairing:** UDP broadcast beacon on the LAN (or manual address); one-time pairing code (5 min); mutual TLS with self-signed certificates, **fingerprints pinned** at pairing; revocation (`jarvis nodes remove`).
- **Roles:** the **primary** owns the database, secrets, Telegram, and the scheduler. The **extension** is stateless for user data and exposes inference services (`llm`, `embed`, `stt`, `tts`, `rerank`) plus a capability/health report (free RAM, temperature, battery, load, models present, tier-2 eligibility).
- **Placement engine:** for each service request choose a node using: required capability, free-RAM admission (Stage 4), thermal/battery state, measured latency/throughput (EWMA), data sensitivity (vault-adjacent calls never leave the primary), and locality (prefer local if equally good). Decisions are logged for debugging.
- **Transparency:** callers use `LlmClient` etc.; the cluster layer sits behind the same traits. **Fallback is mandatory:** every offloaded call has a local fallback (maybe weaker) and a deadline; when node B vanishes mid-request, retry locally once.
- **Tier-2 on node B:** if node B passes the benchmark (Stage 16) and the primary asks for a hard offline question, B stops its other services, loads the larger model, answers, and returns to normal. Never split one model across phones.
- **Health & discovery:** heartbeats; partitioned behaviour is documented and tested; no split-brain because only the primary writes.
- **Failover (stretch, behind a flag):** `jarvis promote` rebuilds the primary role on node B from the Supabase backup (Stage 12).

**Acceptance:** two daemons on the laptop (two containers with different resource limits) pair, offload, survive node death, and refuse unpaired peers; mTLS tests (wrong cert, expired, replay); placement unit tests with synthetic capability reports; a test that sensitive calls never leave the primary.

**Device checks:** two real A10s on home Wi-Fi and on a phone hotspot; throughput and latency per offloaded service; thermal behaviour when both nodes work.

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 12.
