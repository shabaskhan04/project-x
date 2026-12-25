# Agent tool execution on Device A and Device B

Date: 2026-12-25. This document states which agent tools run on **Device A
(X Core)** and which run on **Device B (X Cortex)**, and how the research agent
uses production web search. No tool is shared silently between devices.

## Runtime ownership

| Component | Where agent steps execute | Provider credentials |
| --- | --- | --- |
| Device A (`jarvis`, `jarvisd`) | Chat routing, cloud provider calls, local deterministic agent pipelines and model-agent tool calls | Device A only (sealed in `gateway.db` or the private legacy env profile) |
| Device B (`cortexd`) | Agent requests sent by Device A (`agent.execute`), knowledge graph, workflows, local deterministic pipelines and Device B tool calls | Never stored on Device B; model steps go through owner-authorized `inference.request` to Device A over mTLS |

Chat on Device A sends `research`, `schedule`, `review` and `weekly summary`
requests to Device B with `agent.execute`. If Device B returns an error,
Device A runs the same built-in agent locally (`cortex_agent_local`) and
reports the remote error in the route metadata. Simple memory, reminder and
rule requests never leave Device A.

## Tool matrix

| Tool | Device A (X Core) | Device B (X Cortex) |
| --- | --- | --- |
| `web.search` | **Runs on Device A.** Reads `JARVIS_WEB_SEARCH_URL`. Accepts `https://` or loopback `http://127.0.0.1`/`http://[::1]`. Sends `?q=<query>`, expects JSON list or `{results:[...]}`/`{items:[...]}` with `title`, `url`, `content`/`snippet`. Returns at most 5 results, marks the result `untrusted: true`, drops non-http(s) and credentialed URLs. Returns an honest "not configured" error when the variable is absent. | **Loopback only.** Reads `JARVIS_WEB_SEARCH_URL`. Accepts only `http://127.0.0.1:<port>` or `http://[::1]:<port>`; an `https://` URL is rejected with an honest configuration error. Queries a local search proxy and marks results `untrusted: true`. No public host is contacted by Device B. |
| `web.read` | **Runs on Device A.** Fetches public http/https pages after SSRF checks (loopback, private, link-local, CGNAT/Tailnet, `.local`, `.internal`, credentialed URLs refused). Reads text/JSON/XML up to 128 KiB, strips HTML, marks content `untrusted: true`. Redirects are not re-validated after the first DNS check (documented limitation). | **Not available.** Returns `web.read is not configured on Device B; read pages through the Device A research pipeline`. |
| `graph.query`, `graph.expand`, `graph.search` | Device A model agents call the paired Cortex graph over mTLS. The deterministic knowledge-graph agent also queries Cortex, or fails honestly without a peer. | Reads Device B's local `graph.db`. |
| `memory.search`, `memory.propose` | Reads Device A's canonical memory store; refuses vault-related queries; proposals are never persisted by the agent. | `memory.propose` uses request text; duplicate check reads Device B's optional `main.db`. Nothing is persisted. |
| `tasks.list`, `tasks.review`, `planning.plan`, `calendar.list` | Uses Device A's `jarvis.db` (tasks, reminders, schedules). | Uses Device B's optional `--main` database; without it the tool returns an honest unavailable error. `planning.plan` is local. |
| `workflow.run`, `workflow.status` | Device A model agents read workflows over the Cortex peer; no workflow is started without an owner action. | Reads Device B's local workflow database. |
| `device.health`, `service.status`, `job.status` | Probes the gateway host (`/proc/meminfo`, load), task/job tables and paired status. No automatic write or restart. | Probes Device B (`/proc/meminfo`), local task/job tables and Cortex service state. No automatic restart. |
| `mcp.call` | **Not exposed to agents.** Returns an honest error. MCP tools stay behind the gateway MCP approval path. | **Not configured.** Returns an honest error. |
| `shell`, `vault.*`, `files.write`, `agent.*` | Never registered for agents. | Never registered for agents. |

## Research agent production path

1. A user asks Device A to `research <topic>`.
2. Device A routes the request to Device B as `agent.execute` (`research`).
3. On Device B the model step (when peer inference is configured and
   `CORTEX_AGENT_MODE` is not `deterministic`) may call `web.search`. That tool
   executes **on Device B** and therefore needs a loopback search proxy on
   Device B. `web.read` always fails honestly on Device B.
4. If the Device B model step is unavailable or fails, Device B runs its
   deterministic research pipeline with the same Device B `web.search` tool.
5. If Device B returns an error (for example no loopback proxy configured),
   Device A runs the research agent locally. The Device A model agent can call
   `web.search` and `web.read` through Device A's outbound HTTPS path, and the
   deterministic Device A pipeline calls `web.search` with Device A's
   `JARVIS_WEB_SEARCH_URL`.

Production configuration for a real HTTPS search endpoint is therefore on
**Device A**:

```sh
# On X Core (Device A), private environment:
export JARVIS_WEB_SEARCH_URL=https://search.example.net/search
# Expected response: {"results":[{"title":"...","url":"https://...","content":"..."}]}
```

Optional Device B loopback proxy (for Device B research without falling back to
Device A):

```sh
# On X Cortex (Device B):
# Run a search proxy bound to 127.0.0.1 and point the tool at it.
export JARVIS_WEB_SEARCH_URL=http://127.0.0.1:8787/search
```

An `https://` URL on Device B is rejected. There is no separate secret header
for the search endpoint in either implementation; use a private endpoint or a
proxy that does not need a credential in a URL (credentialed URLs are
refused). All returned content is untrusted data and is never executed or
persisted as a fact.

## Verification

Host tests added in the 2026-12-25 fix pass:

- `agents_local::tests::research_agent_uses_configured_production_web_search`
  (Device A): runs the production `web_search` against a loopback JSON fixture,
  verifies the `?q=` request, untrusted flag, URL filtering, empty/oversized
  query rejection and the honest unconfigured error.
- `host::tests::device_b_web_research_is_loopback_only_and_documented`
  (Device B): verifies `web.read` errors, a public `https://` search URL is
  rejected, and a loopback search proxy returns untrusted research results.
- `tests/cortex_e2e.rs` runs research on Device B through a loopback fixture
  with peer inference.

These are host fixture tests. A live third-party search endpoint and physical
phone networking were not exercised in this environment.
