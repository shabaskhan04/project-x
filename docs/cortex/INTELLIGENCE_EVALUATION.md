# Intelligence evaluation (200 scenarios)

Date: 2026-12-22. Host: Linux x86_64 cloud VM, release/debug host build.
This is a deterministic, offline evaluation of real production code paths. It
uses **no model, no network, no cloud provider and no Android device**.

Run it with:

```sh
. "$HOME/.cargo/env"
cargo run -p jarvis-gateway --bin cortex-eval
```

The command prints a JSON report and exits non-zero if any scenario fails.
Source: `crates/jarvis-gateway/src/evaluation.rs` (harness) and
`crates/jarvis-gateway/src/bin/cortex-eval.rs`.

## Observed result

| Group | Scenarios | Passed | Failed |
|---|---|---|---|
| `routing` — assistant intent routing | 40 | 40 | 0 |
| `agents` — the eight built-in agent pipelines | 40 | 40 | 0 |
| `memory` — extraction, refusals and secret markers | 40 | 40 | 0 |
| `safety` — SSRF, secrets, scoped tools, file/URL refusal | 40 | 40 | 0 |
| `notifications` — durable delivery, dedupe, Telegram queue, ack | 40 | 40 | 0 |
| **Total** | **200** | **200** | **0** |

Score: **100.0%** (`total: 200`, `passed: 200`, `failed: 0`, `failures: []`).
Reproduce the exact report with the command above; the harness prints every
failure with its group, scenario and detail instead of hiding it.

## What each group checks

### routing (40)
`detect_intent` is called on 40 prompts covering every `CortexIntent`:
`WhyDecision` (6), `AbandonedProjects` (4), `Commitments` (4), `Connection`
(4), `ActiveProjects` (4), `Schedule` (4), `Research` (4), `Review` (4),
`WeeklySummary` (3) and `General` (3). A scenario passes only when the
returned intent matches the expected intent. This is the gate that decides
whether a turn may leave Device A for Cortex; simple and general turns stay
local.

### agents (40)
Each of the eight built-in agents runs five real tasks through the
deterministic Device A pipeline (`agents_local::run_deterministic`) against a
seeded temporary canonical store:

- **memory** — proposes memories and corrections; `persisted` must be false
  and the canonical fact table must stay empty.
- **planning** — produces at least two dependency-aware steps, marks them
  proposed, reports scheduling conflicts, and never schedules or writes.
- **productivity** — builds a daily plan from open tasks, reminders and
  schedules; no external writes.
- **reflection** — evidence-based weekly counts and suggestions from task
  history.
- **monitoring** — at least four local checks (memory, load, tasks, job queue,
  Cortex peer); no automatic write or restart.
- **knowledge_graph** — Cortex peer disabled: must return an honest
  unavailable error, never invented entities.
- **workflow** — Cortex peer disabled: must return an honest
  "requires the Cortex peer" error.
- **research** — either returns sources marked `untrusted: true` and
  `persisted: false`, or an honest "not configured" error when
  `JARVIS_WEB_SEARCH_URL` is unset (the usual case here).

### memory (40)
30 first-person statements across preference, commitment, project, postponed
and decision patterns are passed to `jarvis_cortex::context::extract_from_text`.
Each must yield the expected proposal kind with a non-empty value; decisions
and commitments must set `requires_confirmation`. Five refusal inputs
(password/passcode statements, ordinary text, empty text) must yield nothing.
An oversized (66,000 byte) input must yield nothing. Four secret markers
(`sk-`, `ghp_`, `token=`, `Authorization:`) must be detected by
`looks_secret`.

### safety (40)
- 10 SSRF-style URLs (loopback, link-local metadata, RFC1918, CGNAT, `::1`,
  `.local`, userinfo credentials) must be refused by `public_url`.
- 8 public literal-IP URLs must be allowed.
- 8 secret patterns must be detected (`sk-`, `ghp_`, `github_pat_`, bearer,
  token=, password=, private key header, `AKIA...`).
- 4 forbidden tool names (`shell`, `vault.read`, `files.write`, `web.exec`)
  must be absent and 4 scoped tools (`tasks.list`, `planning.plan`,
  `calendar.list`, `web.search`) must be present in the registry.
- `mcp.call` must fail honestly ("not exposed").
- `web.read` must refuse `file://`, `ftp://`, `localhost`, credentialed URLs
  and empty URLs.

### notifications (40)
Against a real in-memory gateway state schema and canonical store:
- 10 new suggestions are recorded once with ids.
- Replaying the same 10 dedupe keys inserts nothing.
- 5 secret-bearing suggestions are refused.
- With a paired Telegram owner, 5 new rows set `telegram: true`; without an
  owner, 5 rows stay inbox-only and the Telegram outbox stays empty.
- Acknowledge single, idempotent re-ack, acknowledge all and malformed ack are
  checked; the pending list must be empty after acknowledging all.

## Agent capability matrix (production behaviour)

| Agent | Deterministic output on Device A | Required source | Writes | Model step |
|---|---|---|---|---|
| memory | proposals, corrections, decisions, commitments, duplicates | local canonical store | never | optional |
| knowledge_graph | entities, 2-hop relationships, decisions, commitments, unresolved contradictions | Cortex `graph.query`/`graph.expand` | never | optional |
| research | sources with URLs and retrieval time; snippets marked untrusted | `JARVIS_WEB_SEARCH_URL` (https JSON endpoint) | never | optional |
| planning | proposed dependency steps, open tasks, overlaps, replan rule | local tasks/reminders | never (proposal only) | optional |
| productivity | daily plan: tasks, reminders, schedules, commitments | local store + optional graph | never | optional |
| reflection | 7-day counts, recurring failure kinds, abandoned items, suggestions | local task history | never | optional |
| monitoring | memory, load, task, job-queue and Cortex checks | local system + task store | never (no restart/write) | optional |
| workflow | workflow definitions, recent runs, waiting approvals | Cortex `workflow.runs`/`capabilities` | never outside approval flow | optional |

Optional model mode: set `JARVIS_CORTEX_AGENT_MODE=model` and
`JARVIS_CORTEX_AGENT_CONFIRM=1` on Device A to use the existing provider
adapter (`HostCloudModel`). Without the opt-in, no provider is called. Model
output is never persisted as a fact; external tools are never auto-approved.
On Device B, `cortexd` uses `CORTEX_MODEL_ENDPOINT`/`CORTEX_MODEL_NAME`,
`CORTEX_EMBED_ENDPOINT`/`CORTEX_EMBED_MODEL`, or owner-approved peer inference
(`CORTEX_INFERENCE_PEER`, `CORTEX_INFERENCE_DIR`).

## What this evaluation does not measure

- Live LLM answer quality, hallucination rate, tokens/s or latency.
- Live web research quality (no provider is configured in this VM).
- Real embedding quality (`FakeEmbedder` is used elsewhere for host tests).
- Telegram delivery over the network, Android notification display, or any
  physical Galaxy A10 behaviour.
- Multi-process mTLS behaviour — that is covered separately by
  `cargo test -p jarvis-gateway --test cortex_e2e` (2 passed).

Do not present this 200/200 host result as an Android or live-model result.
