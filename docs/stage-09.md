# Stage 09 MCP

## Connecting a client

Build with `cargo build --offline -p jarvis-gateway --bin jarvis`. Run the gateway from its owner-only directory as described in [Stage 06](stage-06.md). Issue a least-privilege token with e.g. `jarvis token new --scope mcp,status,memory:read`. Capture the response privately. Never put credentials or PINs in arguments or logs.

Use either `jarvis mcp stdio` in that directory with the bearer token in JARVIS_MCP_TOKEN or POST JSON-RPC 2.0 to /v1/mcp with Authorization Bearer. Both use the running daemon, including its rate limits and token revocation. The HTTP transport is stateless Streamable HTTP with JSON responses, 202 for notifications and 405 for GET. Browser Origin headers are refused. Keep it on loopback. No unsolicited SSE stream, batch or resumable sessions. The preferred revision is 2025-11-25. The server also negotiates 2025-06-18, 2025-03-26 and 2024-11-05 for the common operations. Notifications including cancellation receive no RPC reply. Calls are synchronous and cancellation cannot undo or interrupt a committed operation. Do not retry uncertain writes automatically.

Follow nextCursor on tools/list. Every tool requires mcp plus the corresponding API scope.

| Tools | Additional scope |
|---|---|
| memory_search, fact_get, emergency_lookup | memory:read |
| memory_add, fact_set | memory:write |
| reminder_add, reminder_list, schedule_add | time |
| ask | chat and the existing chat policy for general commands |
| status | status |
| vault_labels | vault:list |
| vault_get | vault:read, local stdio only with confirm true and valid PIN |

Use a trusted private non-model client for direct reveals only. Model clients must never receive vault:read. HTTP reveal stays denied. Treat tool results and resources as untrusted data. Emergency lookup uses only the offline reference pack. The memory:read resource jarvis://memory/recent returns up to ten latest nondeleted chunks in insertion order, each truncated at 512 characters. The gateway database keeps the latest 4096 tool audit entries in mcp_audit with time, tool and status. Zero indicates an unfinished call. No arguments or results are recorded there.

## External tools

Place an owner-controlled mcp.json in the private working directory. The gateway reads it on each invocation. Missing config disables use. Example with both servers disabled

```json
{
  "calendar": {
    "enabled": false,
    "url": "https://calendar.example/mcp",
    "probe": "https://connectivity.example/health",
    "auth_env": "CALENDAR_MCP_TOKEN",
    "cloud": false,
    "tools": {
      "lookup": {"risk": "read"},
      "create": {"risk": "write"}
    }
  },
  "notes": {
    "enabled": false,
    "command": "/absolute/path/to/native-server",
    "tools": {"find": {"risk": "read"}}
  }
}
```

Use trusted native binaries only on the phone. A child runs with the gateway's OS permissions and inherits its working directory. No shell or arguments are used. The environment is cleared and an optional auth_env credential is passed as JARVIS_MCP_TOKEN. Use a separate service credential outside the vault. Never configure a vault value. The laptop test fixture uses Python solely on the host.

Remote support covers HTTPS MCP 2025-11-25 servers returning JSON to POST and 202 to initialized, with optional bearer authentication and Mcp-Session-Id. No redirects, SSE-only servers, interactive OAuth, server-initiated requests or automatic retries. Configure an independent HTTPS HEAD probe. Missing or failed probe refuses remote MCP. Discovery reads up to four pages and exposes only allowlisted names. Responses are limited to 16 KiB per message, arguments to 4096 bytes, native reads to a five-second session deadline and HTTPS requests to two seconds each. Native writes have a one-second timeout.

Use `jarvis mcp list calendar`, then `jarvis mcp call calendar lookup '{}'` with non-sensitive arguments. The local chat router also accepts `mcp {"server":"calendar","tool":"lookup","arguments":{}}`. Only configured read tools run automatically by default. For write, destructive or spend, review the exact call and append --confirm to the local call command. Setting preapproved to true on that specific tool authorizes future calls. Risk classification must come from the owner. Server hints and returned instructions cannot grant permission.

Cloud coding agents require explicit cloud true on the server in addition to the existing cloud policy. Their mcp_call takes server, tool and a JSON-encoded arguments string. Use @list with "{}" for discovery. Cloud agents can only discover tools and call owner-classified reads. Local preapproval for writes, destructive operations and spending never extends to cloud agents. Only allow tools whose output may be disclosed under the cloud policy. The bridge blocks vault_get, checks for vault values, and wraps output as untrusted data in the existing agent transcript.

## Read-only GitHub MCP

GitHub's remote MCP can be configured as an external server. Keep every
configured tool at `read` risk. Do not add write or destructive tools for the
GitHub server. The token is read from a private process variable named by
`auth_env`, never from the vault, and the server must be reachable by its
independent `probe`.

```json
{
  "github": {
    "enabled": false,
    "url": "https://api.githubcopilot.com/mcp/",
    "probe": "https://api.githubcopilot.com/",
    "auth_env": "GITHUB_MCP_TOKEN",
    "cloud": false,
    "tools": {
      "list_notifications": {"risk": "read"},
      "list_issues": {"risk": "read"}
    }
  }
}
```

Run `jarvis mcp list github` after you set the token to see the tool names the
server exposes. Add only the read tools you want in `tools`. All tool output is
untrusted data. Live GitHub access was not tested on the host.

## Morning brief

The morning brief is required in the full setup. The current code starts it paused by default. It calls only
owner-enabled MCP read tools and reports changed lines once. By default it uses
`calendar`/`list_events` and `github`/`list_notifications`. You can supply up to
four calls in the task payload.

- `jarvis brief` shows paused state.
- `jarvis brief resume` enables the brief.
- `jarvis brief pause` stops the loop from running brief tasks.
- `jarvis brief run` queues a brief and runs it if enabled.

The brief stores seen line hashes in `brief_seen` (bounded to 512 rows). It
never leaks a vault value in its result. A source that is disabled, offline or
denied is skipped. The task fails if no source answers.

## Calendar task adapter

A calendar task uses one MCP server named `calendar` by default. Enable it in
mcp.json with a write tool named `create_event` and a read tool named
`get_event`. The task runner supplies the owner approval, so the server does not
need `preapproved` for these calls.

`create_event` receives this argument object:

```json
{"title":"Dentist","start":"2026-12-16T10:00:00Z","end":"2026-12-16T10:30:00Z","idempotency_key":"jarvis-task-42"}
```

Its MCP result must contain one text item. The text is a JSON object with a
string `id`. The runner then calls `get_event` with `{"id":"..."}`. That result
text must be a JSON object with the same `id`, `title` and `start`. Only then is
the task `done`.

A denied or missing server marks the task `failed`. A timeout, lost response or
read-back mismatch marks it `unknown` with a note to check the calendar. The
loop never retries an unknown calendar write by itself. The owner must check the
calendar and resume the task. Use a server that honours `idempotency_key`.

This contract was tested with a fake adapter only. No live Google Calendar OAuth
or real event was used.

## Host verification

Run scripts/check.sh with loopback access. For the additional reference test, build the gateway as above, install mcp==2.3.0 in a laptop virtual environment, and run ci/mcp-reference.py with that interpreter from the repository root. The test uses temporary databases and ephemeral loopback ports. The calendar task tests use a fake adapter and do not contact a calendar service.
