# Stage 9: MCP

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 14 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** Jarvis as an MCP server and as an MCP client.

**Deliverables**
- **MCP server:** JSON-RPC 2.0 over stdio and Streamable HTTP; tools: `memory_search`, `memory_add`, `fact_get`, `fact_set`, `reminder_add`, `reminder_list`, `schedule_add`, `status`, `ask`, `emergency_lookup`, `vault_labels` (labels only; `vault_get` requires a scoped token and the reveal policy), plus resources for recent memories. Per-token scopes and an audit log.
- **MCP client:** registry in config of servers (stdio command or URL, auth, allowed tools); discovery; **tool-use bridge** so the router and cloud agents can call external tools; per-server enable/disable; timeouts; output size caps; **no remote MCP use while offline** (queued or refused with a clear message).
- **Permission model:** each external tool has a risk class (`read`, `write`, `destructive`, `spend`); `write+` requires owner confirmation through the active channel unless pre-approved; all calls are logged; tool *outputs are untrusted data* and can never trigger further privileged actions without the same gate (prompt-injection defence).

**Acceptance:** conformance tests against a reference MCP client (initialize, list, call, errors, cancellation, pagination); a malicious-tool-output test (instruction embedded in a tool result is not executed); scope tests (a token without `vault:read` cannot reveal).

**Device checks:** stdio MCP servers that need Node/Python are **not** run on the A10; document which remote servers are supported and that local ones must be native binaries. Measure RSS when two MCP clients are connected.

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 10.
