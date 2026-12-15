# Stage 13: Dashboard (Vercel)

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 12, 13 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** a remote control and viewer that never talks to the phone directly (default).

**Deliverables:** Next.js (App Router) + TypeScript app in `dashboard/`, Supabase Auth (owner only, MFA recommended), pages: **Status** (heartbeats, node health, queue depths, last errors), **Chat** (writes `ask` commands, shows results), **Memory** (browse/search/edit facts and chunks with client-side decryption), **Vault** (labels only; reveal requires re-entering the passphrase client-side and the owner's PIN; no values in server logs), **Reminders/Schedules**, **Jobs/Agents** (progress, transcripts), **Nodes**, **Backups** (snapshots, restore instructions), **Settings** (policies, MCP servers, spend caps). Optional **direct mode**: if the phone is reachable through a tunnel (Tailscale or Cloudflare Tunnel; both have ARM builds), a proxy route forwards to the phone API with a scoped token.

**Details:** strict CSP; no third-party scripts; all secrets in Vercel environment variables or client-side only; no server-side decryption keys; accessible and mobile-first layout.

**Acceptance:** Playwright tests against a local Supabase; RLS-enforced access; XSS tests on user-controlled text; Lighthouse performance and accessibility ≥ 90; end-to-end test: dashboard command → fake device agent → result visible.

**Device checks:** command round-trip time while the phone is online; behaviour when the phone is offline (command waits, shows pending).

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 14.
