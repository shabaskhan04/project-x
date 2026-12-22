# Cortex architecture decisions

1. **Separate derived databases on Device B.** XGraph and Cortex state live in
   `graph.db` and `cortex.db`. Device A `jarvis.db` stays canonical and the new
   feed table is device-local, so the existing backup policy and restore tests
   stay intact. Cortex state is rebuildable and not required for restore.

2. **Change feed instead of SQLite file copying.** `016.sql` adds
   `cortex_changes` with triggers and monotonic sequence numbers. Records carry
   a stable id (`facts:<id>`, `decisions:<id>`, `chunks:<id>`) and the sequence
   number as revision. Deletions are tombstones. Payloads that would contain a
   vault value become redacted tombstones.

3. **Apply-then-mark sync with serialized canonical facts.** Graph operations
   are idempotent for identical values, so crash-after-apply replays safely.
   Superseded canonical records close the corresponding conflict through
   `graph_superseded_sources` instead of leaving an open contradiction.

4. **Typed peer frames, no new transport.** `jarvis-services` keeps the Stage 11
   mTLS transport and adds one `Op::Cortex(name)` frame with a fixed 12-op
   allowlist. Pairing and role inference are unchanged. Unknown names are
   rejected before any handler runs.

5. **Agent definitions are data; trust is in code.** The model proposes an
   action; runtime code validates the tool against the agent allowlist,
   enforces approval and the write ledger, and treats all tool output as
   untrusted. Vault tools, shell-like tools and `agent.*` names are refused at
   definition time.

6. **External writes are at-most-once at the runtime level.** The write ledger
   marks an intent uncertain before the call. A retry after an uncertain or
   completed outcome is refused. Workflows persist a completed step before the
   next step, so restarts do not repeat it.

7. **Conservative extraction.** Clear first-person statements are extracted
   deterministically (no model tokens). Extracted graph data is marked
   `reported`, never `confirmed`. Missing decision reasons stay `NULL` and are
   surfaced as unknown.

8. **Privacy defaults in packets.** Canonical facts/records are local-only for
   cloud providers unless the caller passes `cloud_authorized = true`. Graph
   records are filtered by privacy class for local vs cloud providers. The
   final packet is scanned for vault values.

9. **Schedules use UTC.** Workflow `at_hour_utc` is UTC to avoid depending on
   device time zone data on Cortex. A single-device local time zone schedule
   can be added later without changing stored runs.

10. **Resource reserve raised to 350 MiB for Cortex.** The existing services
    governor default (150 MiB for model processes) is unchanged to avoid
    changing Stage 4 behavior. The Cortex budget default is 350 MiB and is
    configurable; both are documented in HARDWARE_BUDGET.md.

11. **No gateway-chat or dashboard wiring in this session.** The host bridge
    traits (`CortexHost`, `WorkflowEnv`) are provided, but `jarvis-gateway`
    routes and the Next.js dashboard were not changed. Adding routes or UI
    without a verified integration would be misleading, so this remains an
    explicit open item.

12. **Real model adapters are host-supplied.** `CortexHost::run_agent` and
    `embed` are interfaces. The built-in `cortexd` default host returns a clear
    "not configured" error. A gateway-backed host can implement them using the
    existing provider manager and approval rules.
