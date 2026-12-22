# Cortex integration report (second implementation pass)

Date: 2026-12-22. Branch: `freebuff/c21b5b1e858ef4dbc3e69af7`.
All changes are local checkpoint commits on the feature branch. Nothing was
pushed, deployed or published. A later production readiness pass (2026-12-22)
completed the previously listed gaps (detached sessions, deterministic agents,
peer inference, notification delivery, 100k sync, 200-scenario evaluation); see
[RELEASE_READINESS.md](RELEASE_READINESS.md) for the current verdict.

This pass connected the existing isolated Cortex components to the gateway,
assistant pipeline, dashboard and dual-process test path. It did not rewrite the
existing graph, agents, workflows or protocol implementations.

## Integration dependency map

```
Telegram / voice / CLI / HTTP chat
            |
            v
jarvis-gateway  answer_turn()  (shared turn pipeline)
   |  deterministic rules, commands, vault, memory hit -> local only
   |  memory miss / graph question -> Cortex graph.query / graph.expand
   |  scheduling / research / review -> Cortex agent.execute
   |  any Cortex failure or miss -> existing local / cloud queue path
   v
CortexBridge (crates/jarvis-gateway/src/cortex.rs)
   |  circuit breaker, bounded deadline, one retry max, capability cache
   v
jarvis-services::cluster::Peer (existing mTLS peer transport)
   |  Op::Cortex(name), fixed allowlist CORTEX_OPS (17 operations)
   v
jarvis-cortex::protocol::CortexRuntime (Device B)
   |-- jarvis-graph (graph.db)          temporal graph, decisions, conflicts
   |-- jarvis-cortex sync / workflows / proactive (cortex.db)
   |-- jarvis-agents runtime             tools + model adapter
   v
CortexHost: DefaultHost (built-in, no model) or host adapters
```

Canonical memory stays on Device A:

```
jarvis.db facts/decisions/chunks
   -> triggers -> cortex_changes (migration 016, device-local)
   -> gateway cortex-sync thread -> graph.sync batches -> Device B
   -> graph.apply_records + extraction + semantic/context indexes
```

## What is now connected

### Gateway and assistant pipeline

- `crates/jarvis-gateway/src/cortex.rs` adds `CortexBridge`, a peer client
  built on the existing paired mTLS `Peer`. Configuration:
  `JARVIS_CORTEX_ADDR` or `CORTEX_PEER_ADDR` (`host:port`),
  `JARVIS_CORTEX_DIR` (identity directory), `JARVIS_CORTEX=0|off|false`
  disables it, `JARVIS_CORTEX_SYNC_SECONDS` enables the background sync
  thread, `JARVIS_CORTEX_TICK_SECONDS` sets the slow workflow/proactive tick.
- Every request-path call uses one attempt, a bounded timeout and a circuit
  breaker (2 s base backoff, doubling, capped at 60 s). Application-level
  answers such as `busy` or `denied` do not open the transport circuit.
  Capabilities are cached after the first successful call.
- The shared `answer_turn` pipeline (Telegram, voice, CLI, HTTP) calls
  `cortex_answer` only for eligible turns. `Command`, `Blocked` and `MemoryHit`
  turns never call Cortex. Vault-related or secret-like text is refused before
  any network call.
- Deterministic intent routing (`detect_intent`) maps:
  - "why did I decide / reason for" -> `graph.query` decision answer with
    recorded reason or explicit "not recorded";
  - "active projects", "unfinished commitments", "how are X and Y connected"
    -> `graph.query` and `graph.expand` answers with source ids;
  - schedule / research / review / weekly summary -> `agent.execute` on the
    planning, research or reflection agent;
  - active projects, abandoned projects, general graph questions -> graph
    answer, or `None` so the existing local/cloud path continues.
- Graph answers are single-line and bounded to about 900 characters because
  Device A task and turn rows reject control characters and cap text. Source
  record ids and confirmation state (`confirmed` / `reported`) are shown.
  Missing evidence returns an honest statement; no reason or project history is
  invented.
- When Device B is off or the circuit is open, the call is skipped or fails
  quickly and the local/cloud path runs. Device A rules, commands, reminders,
  vault, exact memory hits and local fallback are unchanged.
- The gateway `/v1/status` response now includes a `cortex` object with
  address, connection state, circuit state, failure count, last operation,
  last latency and last error. The dashboard uses it.
- `agent.execute` failures return an explicit
  `cortex_agent_unavailable` route and do not fabricate an answer.

### Cortex protocol and operations

`CORTEX_OPS` in `jarvis-services` now contains 17 fixed operations:

`cluster.health`, `cluster.capabilities`, `agent.execute`, `agent.cancel`,
`agent.status`, `graph.query`, `graph.expand`, `graph.sync`, `memory.extract`,
`memory.enrich`, `embedding.generate`, `workflow.execute`, `proactive.status`,
`proactive.configure`, `workflow.tick`, `workflow.save`, `workflow.runs`.

New handlers in `jarvis-cortex/src/protocol.rs` and `workflows.rs`:

- `graph.sync` accepts canonical records in bounded batches, marks source
  revisions, and resolves superseded-source conflicts.
- `workflow.save` validates and stores an owner-authored workflow definition.
- `workflow.runs` and `workflow.tick` list history and run scheduled/waiting
  workflows.
- `workflow.execute` supports `dry_run: true` for validation without side
  effects.
- `proactive.configure` accepts `tick: true` to evaluate rules once.

### Incremental memory synchronization

- The gateway starts one background thread named `cortex-sync` when
  `JARVIS_CORTEX_SYNC_SECONDS` is set (clamp 2–3600). Each interval it opens
  the canonical store and gateway state, reads the change feed from the saved
  cursor, and pushes batches of 32 records through `graph.sync`.
- Cursor state is stored in the gateway state table `cortex_client`. If
  Device B reports a lower cursor (for example after its derived database was
  rebuilt), Device A rewinds and resends from there. Apply is idempotent, so
  resend does not duplicate.
- `POST /v1/cortex/sync` triggers one bounded catch-up pass on demand.
- Corrections, deletions (tombstones), vault redaction, duplicate suppression
  and stale-graph protection use the existing `jarvis-cortex::sync` behavior
  from the first pass; no manual CLI step is needed when the gateway is
  configured.
- On the same slow tick, the thread calls `workflow.tick` then
  `proactive.configure {tick:true}`. Notification output is currently
  ignored (see `REMAINING_LIMITATIONS.md`).

### Model, tool and agent adapters

- `HostCloudModel` in `crates/jarvis-gateway/src/cortex.rs` implements the
  agent `Model` trait using the gateway's existing cloud answer path. It
  needs explicit owner opt-in `JARVIS_CORTEX_AGENT_CONFIRM=1`, refuses agents
  that disallow cloud or require local-only routing, refuses
  `JARVIS_CORTEX_MODEL=offline`, bounds prompt size, rejects secret-like
  output and parses one JSON action/final/clarify reply. Errors say which
  capability is missing.
- `run_local_agent` registers real tools on Device A: `memory.search`
  (canonical store with vault checks), `graph.search` (Cortex peer when
  configured), `memory.propose` (proposals only; never persists) and
  `device.health`. External tools are never auto-approved (`DenyAll`).
- `POST /v1/cortex/agent/run` tries Device B `agent.execute` first; on
  failure it runs the agent locally on Device A with the host adapter and
  reports `node: "local"` and the remote error.
- `cortexd` runs a production host (`host.rs`): deterministic agent tools run
  on real graph/workflow data, and model/embedding calls use configured local
  endpoints (`CORTEX_MODEL_ENDPOINT`/`CORTEX_EMBED_ENDPOINT`) or owner-approved
  peer inference through Device A (`CORTEX_INFERENCE_PEER`). Without those, ops
  that need a model return a clear honest error. Cloud credentials stay on
  Device A.
- On Device A the eight built-in agents also run deterministic evidence-backed
  pipelines without a model (`agents_local.rs`); model mode is an explicit
  owner opt-in.

### Two-process end-to-end test

`crates/jarvis-gateway/tests/cortex_e2e.rs` starts a real HTTP gateway
(Device A) and a separate child process running `daemon_cortex_in`
(Device B) with separate databases and OpenSSL-generated mutual-TLS identity
files. It verifies:

- pairing and authenticated peer calls between the two processes;
- a vault canary saved through local `PUT /v1/vault/item` returns 403 on the
  graph query and is absent from the graph database;
- graph query and relationship answers through the normal chat pipeline;
- an honest failure from the agent path when no model is configured;
- local chat fallback while Device B is stopped;
- reconnect and incremental sync after Device B restarts.

Result: `cargo test -p jarvis-gateway --test cortex_e2e` -> 2 passed
(about 7 s). This is a host two-process test, not a phone test.

### Gateway API routes

New authenticated routes (owner/scoped tokens as shown in `ROUTES`):

| Method | Path | Scope | Purpose |
|---|---|---|---|
| GET | `/v1/cortex/status` | status | health, capabilities, routing |
| POST | `/v1/cortex/graph` | memory:read | graph query or entity expansion |
| POST | `/v1/cortex/sync` | admin | push one batch of pending changes |
| GET | `/v1/cortex/agents` | status | agent registry from capabilities |
| GET | `/v1/cortex/workflows` | tasks | workflow list |
| POST | `/v1/cortex/workflows/run` | tasks | run/resume, approve/reject, dry-run |
| POST | `/v1/cortex/workflows/save` | tasks | validate and save a definition |
| GET | `/v1/cortex/workflow-runs` | tasks | run history |
| POST | `/v1/cortex/agent/run` | tasks | remote agent, then local fallback |
| POST | `/v1/cortex/agent/cancel` | tasks | cancel a remote agent run |
| GET | `/v1/cortex/runs` | status | remote agent execution records |
| GET/POST | `/v1/cortex/proactive` | status/admin | read/change proactive rules |
| GET/POST | `/v1/cortex/peer` | status/admin | owner-gated peer inference/embedding settings and quota status |
| GET | `/v1/notifications` | status | durable notification inbox for dashboard and Android client |
| POST | `/v1/notifications/ack` | chat | acknowledge one or all inbox notifications |

All return `availability: live | offline | unavailable` with a `cortex`
diagnostics object instead of failing the dashboard when Cortex is absent.
`docs/openapi.json` was regenerated.

### Dashboard

`dashboard/app/cortex.tsx` adds five pages wired to the live gateway through
`/api/direct` (owner session, no sample data):

- **Cortex** overview: peer status, health, capabilities, routing rules,
  manual sync trigger.
- **Knowledge graph**: SVG explorer with search, progressive entity/edge
  loading, zoom, pan, kind/confirmation/predicate/time filters, neighborhood
  expansion, entity details and relationship evidence.
- **Agents**: registry, task form, run timeline, cancel, honest unavailable
  state.
- **Workflows**: JSON workflow definition editor (triggers, agent steps,
  conditions, actions, connections, scheduling), validate/save, dry-run, run,
  run history, approve/reject.
- **Proactive**: enable/disable, quiet hours, daily limit, snooze, evaluate
  now, suggestion history.

All screens have loading, offline, error and empty states. The workflow
builder is a JSON editor with validation and dry-run, not a drag-and-drop
node canvas. `/api/direct` allowlists were extended for the Cortex routes.
Typecheck and production build pass; browser interaction tests could not run
because no Playwright browser is installed in this environment (see
`REMAINING_LIMITATIONS.md`).

## Feature classification

| Area | Classification |
|---|---|
| Gateway transport, discovery, health routing, circuit breaker, timeouts | Implemented and host-tested |
| Shared chat pipeline integration and deterministic routing | Implemented and host-tested |
| Local fallback when Device B is off | Implemented and host-tested (two-process test) |
| Canonical memory automatic sync, reconnect catch-up, tombstones | Implemented and host-tested |
| Graph answers through chat with source evidence | Implemented and host-tested |
| Agent execution through normal assistant requests | Implemented and host-tested: deterministic pipelines for all eight agents on Device A, remote-then-local fallback; model step needs owner opt-in and provider |
| Real provider/cloud model adapter on Device A | Implemented; host-tested only through existing provider unit tests, not a live provider call in this pass |
| Local inference/embedding adapter on Device B | Implemented with configurable local endpoints or owner-gated peer inference through Device A; unit-tested, no live model called |
| Workflow scheduler and proactive tick via gateway | Implemented and host-tested; suggestions and workflow notify steps go to the durable inbox, Telegram outbox when paired, and `/v1/notifications` |
| Dashboard Cortex pages and API | Implemented; typecheck and build pass; browser interaction not run |
| Android cross-compile and packaging | Blocked by missing NDK/toolchains in this VM |
| Real Galaxy A10 validation, 24 h soak, battery/thermal | Blocked by no physical device |
| Release benchmark 1k–100k records | Completed on host for 1k/5k/10k/50k/100k (100k `complete:true`); see BENCHMARK_RESULTS.md |
| Workflow builder as drag-and-drop canvas | Missing (JSON editor replaces it) |

## Known deviations from the request (updated after the production pass)

- The global gateway mutex issue was fixed for file-backed gateways in the
  production pass: HTTP/Telegram/voice/loop paths use detached per-request
  sessions. In-memory test gateways still use a per-instance lock.
- `xcore start --mode cortex` and a Device B configuration wizard were not
  added. Device B startup uses `cortexd extension` and the Magisk boot script.
- Proactive/workflow notifications are now delivered to the durable gateway
  inbox and Telegram outbox when paired, with `/v1/notifications` for the
  Android client/dashboard. An Android client polling UI is not in this repo.
- There is no drag-and-drop workflow canvas.
- No physical phone measurement was made. Host numbers are labelled as host
  numbers only.
- Android cross-compile was not run in this VM (no NDK); CI workflows define
  the build and artifact packaging.

## Verification in this pass (production readiness pass, 2026-12-22)

- `cargo test --workspace --no-fail-fast`: passed, 0 failed, 3 ignored
  environment-gated tests (see `TEST_RESULTS.md` for exact counts).
- `cargo fmt --all -- --check`: passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: passed.
- `cargo test -p jarvis-gateway --test cortex_e2e`: 2 passed.
- `cargo test -p jarvis-gateway --test concurrency`: 7 passed.
- `cargo run -p jarvis-gateway --bin cortex-eval`: 200/200 passed.
- Dashboard `npx tsc --noEmit`: passed; browser interaction not run.
- `docs/openapi.json` regenerated.
- `cargo deny check`: passed. `cargo audit`: tool install did not finish; no
  result claimed.
- Android cross-compile: blocked (no NDK). Playwright browser tests: not run
  (browser missing).
