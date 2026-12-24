# Project X Cortex architecture

Status: implemented as new Rust crates and storage/services extensions on the
host, with gateway, assistant pipeline and dashboard integration added in the
second pass. Open parts are listed explicitly in
[IMPLEMENTATION_STATE.md](IMPLEMENTATION_STATE.md),
[INTEGRATION_REPORT.md](INTEGRATION_REPORT.md) and
[REMAINING_LIMITATIONS.md](REMAINING_LIMITATIONS.md).

## Roles and data ownership

- **Device A — X Core (primary):** canonical personal memory (`jarvis.db`),
  vault, secrets, Telegram, voice, MCP tools, scheduling, approvals, provider
  routing, final responses. Existing behavior is unchanged.
- **Device B — X Cortex (secondary):** derived, rebuildable state only.
  `graph.db` holds XGraph; `cortex.db` holds sync checkpoints, workflow state,
  agent execution metadata, protocol replay log and proactive settings.
- Device B is optional. If it is unavailable, Device A continues with its
  existing local retrieval; `ContextPacket::local_only` proves the fallback path.

The two phones never share a memory pool. Each memory decision is local and
each device keeps its own resource reserve.

## Crate map

| Crate | Purpose |
|---|---|
| `crates/jarvis-graph` | Embedded SQLite temporal knowledge graph (XGraph). |
| `crates/jarvis-agents` | Universal agent runtime, permissions, orchestrator, 8 built-in agent definitions. |
| `crates/jarvis-cortex` | Sync, hybrid context packets, workflow engine, proactive rules, resource profiles, protocol and `cortexd`. |

Existing crates changed:

- `crates/jarvis-storage`: migration `016.sql` adds the `cortex_changes`
  monotonic change feed with triggers on `facts`, `decisions`, `chunks`, plus
  `cortex.rs` accessors (`cortex_changes`, `cortex_fingerprint`,
  `cortex_contains_secret`, `cortex_live_facts`, `cortex_recent_text`).
  `cortex_changes` is device-local bookkeeping (not backed up; rebuildable).
- `crates/jarvis-services`: the Stage 11 cluster transport gains a typed
  `Op::Cortex(String)` frame restricted to the 12 logical operation names,
  `Peer::cortex`, `Peer::pair_code`, `daemon_cortex` and a public
  `CortexHandler` type. Pairing, mTLS, pinning, revocation, heartbeat and model
  inference roles are unchanged.

## Cluster and protocol

Private connectivity uses the existing mutual-TLS peer transport over:

1. Home Wi-Fi (LAN address),
2. a private Tailscale network (no Funnel),
3. manually configured private addresses.

No service is exposed to the public internet and no remote shell exists.

Logical operations (fixed allowlist `CORTEX_OPS`, 17 operations):

`cluster.health`, `cluster.capabilities`, `agent.execute`, `agent.cancel`,
`agent.status`, `graph.query`, `graph.expand`, `graph.sync`, `memory.extract`,
`memory.enrich`, `embedding.generate`, `workflow.execute`, `proactive.status`,
`proactive.configure`, `workflow.tick`, `workflow.save`, `workflow.runs`.

Envelope: `{protocol: 1, request_id, op, payload}`. The runtime rejects
protocol mismatches, invalid request ids, unknown operations, oversized
requests (> 1 MiB) and oversized responses (> 512 KiB). Responses are cached by
`(request_id, op, payload_hash)` for ten minutes for idempotent replay; a
reused id with different content is rejected as stale. Heavy operations
(`agent.execute`, `graph.sync`, `workflow.execute`, `embedding.generate`) pass
through the resource governor and the single-heavy-task gate.

The client `protocol::call_peer` retries transport failures with bounded
exponential backoff and jitter, and rejects responses with a wrong protocol or
wrong request id.

## XGraph (temporal knowledge graph)

SQLite schema in `jarvis-graph`: `graph_entities`, `graph_aliases`,
`graph_relationships`, `graph_events`, `graph_evidence`, `graph_decisions`,
`graph_conflicts`, `graph_change_log`, `graph_sync_state`, `graph_applied`,
`graph_superseded_sources`, and FTS5 `graph_entities_fts`.

Key properties:

- Relationships carry stable id (`rel-N`), subject, predicate, entity or typed
  value object, source record id, source revision, confidence, confirmation
  (`confirmed|inferred|reported|uncertain`), valid from/until, recorded at,
  superseded by, privacy class and deletion flag.
- Corrections supersede the old row and keep it for historical queries.
- An inferred/unconfirmed relation never replaces a confirmed one; it creates a
  conflict for the owner instead.
- Ambiguous entity lookups return `Ambiguous(ids)` and are never merged.
- Traversal is indexed, bounded (default 2 hops, hard cap 4, max 200 nodes, cycle
  guarded). No query loads the whole graph into memory.
- Decisions keep `reason = NULL` when no reason was recorded. Queries and
  context packets return `reason_known: false` and an uncertainty note instead
  of inventing one.
- `forget_source` tombstones relationships, decisions, events and evidence for a
  deleted canonical record. `prune` removes old tombstones and orphan entities.
- `clear` + canonical replay rebuild the whole derived graph.

## Memory sync

`jarvis-storage` records every change to `facts`, `decisions` and `chunks` in
`cortex_changes` with a monotonic sequence number (used as source revision).
The feed never includes vault rows and replaces any record whose payload
contains a vault value with a redacted tombstone.

`jarvis-cortex::sync` applies records idempotently by
`(source_record_id, revision)` in bounded batches, persists the checkpoint after
each record, skips ambiguous entities, closes supersede conflicts with
`graph_superseded_sources`, and supports `rebuild`. Deterministic first-person
extraction on chunks proposes relationships/decisions/events marked `reported`
(never `confirmed`). Vault data is never synchronized. The existing encrypted
Supabase backup stays in place; Cortex databases are derived and not required
for Device A restore.

## Hybrid retrieval and context packets

`ContextPacket::build[_with_policy]` combines: exact canonical facts,
SQLite FTS5/BM25 chunks, existing embeddings (`Embedder` trait; a failing
embedder falls back to lexical results), temporal scoring from the existing
retriever, graph search, one-hop expansion, decisions, commitments, active
projects and unresolved contradictions. Lists are fused with reciprocal rank
fusion. The result is character-bounded (512..16000, default 4000) with source
identifiers and an explicit `excluded` list.

Privacy: allowed privacy classes are checked before retrieval and again before
the packet is returned. `local` may see all non-vault classes; cloud providers
only see `public`/`internal` graph records, and canonical private facts/records
are omitted unless the caller passes explicit `cloud_authorized = true`. The
final serialized packet is scanned for vault values; a match fails the request.

## Agent runtime

Agents are TOML/JSON configurations executed by one shared runtime
(`jarvis-agents`). Each definition validates id, budgets, tools, memory scopes,
provider routing, retries, triggers and output schema. `allow_vault = true`,
vault tools, shell-like names and `agent.*` tools are rejected at definition
time.

Execution loop: validate task/permissions → build permitted tool list → ask the
model adapter (`Model` trait) → validate arguments → enforce allowlist →
approval for external writes → at-most-once ledger → execute → append bounded
untrusted tool output → repeat until final, clarification, limit or stop.

Guards: max steps (default 6, max 24), runtime budget, token budget, repeated
identical tool call refusal, delegation depth (default 2, max 4), argument and
output size bounds, schema validation for final output, owner approval for
external writes, uncertain-write ledger, cancellation flag. Tool output is
always labelled untrusted data; permissions are enforced by runtime code, not
by the model.

`Orchestrator` runs subtasks with dependencies, `previous_succeeded` /
`previous_failed` conditions, priorities, retry limits, checkpoint save/load,
cancellation and result aggregation. Parallelism is intentionally sequential by
default; resource policy allows one heavy execution.

Built-in agents: memory, knowledge_graph, research, planning, productivity,
reflection, monitoring, workflow. Definitions are compiled in from
`crates/jarvis-agents/agents/*.toml`.

## Workflow engine

JSON/TOML definitions with typed steps only: `memory_query`, `graph_query`,
`agent`, `condition`, `filter`, `wait`, `approval`, `notify`, `transform`,
`mcp_call`. No script evaluation, no Node.js. Triggers: manual, schedule
(interval or UTC hour), event. Runs, step results and cursors are stored in
`cortex.db`; restart recovery turns `running` runs into `paused` and resumes
from the saved cursor without re-running completed steps. Wait and approval
checkpoints persist and resume on `tick` or explicit resume. MCP calls go
through the host callback; workflows never write arbitrary external state
without approval rules. Nine example workflows are compiled in and seeded.

## Proactive assistance

Opt-in (disabled by default). Categories: `deadline`, `commitment`, `postponed`,
`project_inactivity`, `contradiction`. Rules are deterministic over graph
state. Policy: quiet hours (UTC), daily limit, duplicate suppression window,
snooze, per-category opt-in, dismiss. Each suggestion lists evidence and whether
it contains an inference. No external writes, messages or purchases exist in
the proactive path.

## Resource management

`resources.rs`: profiles `LOW_MEMORY`, `BALANCED`, `CHARGING`, `PERFORMANCE`,
`EMERGENCY`. Defaults: reserve 350 MiB, heavy concurrency 1 (2 only in
CHARGING/PERFORMANCE), graph depth 2, agent steps 6, delegation depth 2, batch
32. `ResourceState::evaluate` reads `/proc/meminfo` `MemAvailable`, battery
capacity/status and battery temperature. Under pressure it refuses heavy work,
stops background sync, reduces background processing and reports `busy`.
Existing `jarvis-services::ResourceGovernor` and `ServiceManager` are preserved
for model processes.

## Gateway integration (second pass)

`jarvis-gateway/src/cortex.rs` adds `CortexBridge` on top of the mTLS `Peer`.
It has one-attempt request calls with bounded deadlines, a circuit breaker with
capped exponential backoff, and a cached capability response. `/v1/status`
exposes its state. A `cortex-sync` background thread pushes `cortex_changes`
batches of 32 records to `graph.sync`, keeps the cursor in the gateway state
table `cortex_client`, rewinds on a lower remote cursor, and on a slow tick
calls `workflow.tick` then `proactive.configure {tick:true}`.

The shared `answer_turn` pipeline calls Cortex only after deterministic rules:
commands, blocked turns, vault checks and memory hits stay local. Deterministic
intent routing maps decision, project, commitment, connection, schedule,
research, review and summary requests to graph or agent operations. Any miss or
failure continues the existing local/cloud path. Replies are single-line and
bounded because primary task and turn rows reject control characters.

Agent execution on Device A uses `HostCloudModel` (existing cloud answer path,
owner opt-in, clear capability errors) and a local tool set
(`memory.search`, `graph.search`, `memory.propose`, `device.health`) with no
auto-approved external writes. `/v1/cortex/*` routes expose status, graph,
sync, agents, workflows and proactive settings to the dashboard through
`/api/direct`.

## Security and privacy

Preserved invariants: vault values never enter prompts, graph, context packets,
provider requests, logs or peer sync; tool and retrieved text stay untrusted
data; owner approvals are deterministic callbacks; no shell tool, no remote code
execution, no self-granted permissions; private HTTP storage permissions on
Unix (data dirs 0700, files 0600 where set by `CortexDb`).

## Cloud-first update (2026-12-24)

The owner changed the intelligence architecture to **cloud-first with an
offline-capable deterministic core**. Device A owns credentials, identity,
memory, Telegram, voice, permissions, provider routing, MCP and delivery.
Device B owns the eight agents, graph, retrieval, workflows and reflection and
sends all model requests through Device A over mTLS; it never holds provider
credentials. Cloud APIs supply conversation, reasoning, planning, extraction,
tool selection, research analysis, summarization and agent decisions.

No local conversational model is required or started by default. R1/llama.cpp
is preserved as an optional add-on archive with explicit configuration.
`automatic` routing is now cloud-first (free then unknown cost, never
explicitly paid); `free_only` uses only providers explicitly marked free.
Per-agent model preference uses provider roles sent in the peer request.
See [CLOUD_FIRST_ARCHITECTURE.md](CLOUD_FIRST_ARCHITECTURE.md) for the full
mapping, provider verification notes and limits.
