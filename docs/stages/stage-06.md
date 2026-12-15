# Stage 6: Gateway (local API, CLI, Telegram)

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 13, 14 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** every way in, with security.

**Deliverables**
- **Local HTTP API** (`axum`, bound to `127.0.0.1` and optionally the LAN interface): endpoints in Section 13, bearer-token auth with scopes, request size limits, rate limits, JSON error model, SSE streaming for chat.
- **CLI** `jarvis` (talks to the daemon over a Unix socket): `chat`, `say`, `status`, `doctor`, `memory …`, `vault …`, `reminders …`, `models …`, `sync …`, `pair …`, `export`, `purge`, `selftest`.
- **Telegram bridge:** long-poll `getUpdates` (no inbound port), single-owner **pairing** (`/pair CODE` within 5 minutes; stores `chat_id`; all other chats ignored silently), commands (`/status`, `/reminders`, `/emergency`, `/vault`, `/queue`, `/help`), text messages go through the brain, replies via the outbox. Message size limits, retry/backoff, duplicate-update protection (`update_id`).
- **Vault over Telegram:** reveal requires PIN (set at pairing, stored hashed with Argon2id) and schedules `deleteMessage` after the configured delay; failed PIN attempts lock the channel for an increasing period and alert on other channels.

**Acceptance:** API contract tests (OpenAPI generated and checked in); auth/scope tests; Telegram with a **fake Bot API server**: pairing, ignore strangers, update dedupe, rate-limit handling, PIN flow, auto-delete scheduling; CLI snapshot tests.

**Device checks:** real Telegram token over mobile data and Wi-Fi; long-poll survives network switches; battery drain of an idle poller over 8 hours (target: small; record).

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 7.
