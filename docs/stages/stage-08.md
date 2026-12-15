# Stage 8: Cloud layer, queues, coding agents

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 8.4, 14 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** "local first, then API", safely.

**Deliverables**
- **Connectivity monitor** (A11): multi-target checks with hysteresis; events `Online`/`Offline`; exposes `is_online()` to the router.
- **Provider trait** with Anthropic and OpenAI-compatible implementations (chat, tool use, streaming optional), STT and TTS provider traits; keys from config/secret store; per-provider timeouts, retries with jitter, circuit breaker, **spend caps** (per-day token/cost budget) and a global `cloud off` switch.
- **Redaction pipeline** applied to every outbound prompt: removes vault values (hard), configured patterns (card numbers, government IDs, OTPs, API keys), and anything flagged `private` by the owner; replaces with placeholders and **restores placeholders in the reply locally**. Vault values are excluded by construction, not by regex.
- **Job queue** (`jobs` table): idempotent enqueue, exactly-once *delivery* of results, state `unknown` when a request may have reached the provider but the response was lost (do not blindly retry non-idempotent work; surface to the owner).
- **Offline question queue:** offline "I don't know" questions become `cloud_qa` jobs; when online they run and the answer is pushed (Telegram/notification).
- **Coding agents:** `AgentRunner` executes a bounded tool-use loop against a provider API. Tools: `read_file`, `write_file`, `list_dir`, `run` (allowlisted commands only), all confined to a per-task workspace directory; hard limits on steps, tokens, wall time, output size, and disk. Results, diffs and a transcript go to the outbox. The agent has **no access** to the vault, the main DB, or the owner's data unless a task explicitly mounts a read-only snapshot of selected chunks.
- Escalation rule: tier 1 may mark `needs_cloud`; code decides based on policy (`always|ask|never`), cost cap, and data class.

**Acceptance:** fake provider server tests: redaction (canary vault secret never in any outbound body, ever), placeholder round trip, retry/backoff, circuit breaker, spend cap, `unknown` job semantics, offline→online queue drain, agent sandbox escape attempts (path traversal, symlinks, disallowed commands) all fail.

**Device checks:** TLS validity with the device's clock and CA store (use bundled roots via `webpki-roots`, not the system store); behaviour on captive portals; real API call latency on mobile data.

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 9.
