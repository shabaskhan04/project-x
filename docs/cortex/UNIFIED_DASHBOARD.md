# Unified Dashboard

One Next.js dashboard (`dashboard/`) manages both X Core and X Cortex. There is
no separate Cortex dashboard. The browser talks only to the dashboard server
routes; it never sees the gateway token. Device A talks to Device B only over
the private authenticated cluster connection.

## Authentication and modes

- Supabase owner session proves the caller is `OWNER_ID`. All `/api/direct`
  and `/api/chat/stream` calls check the session first.
- **Direct mode**: `JARVIS_GATEWAY_URL` and `JARVIS_GATEWAY_TOKEN` are server
  environment variables on Vercel (or local Next server). The server proxies
  owner requests to the gateway; token stays server-side.
- **Relay mode**: when direct mode is off, the encrypted device mailbox and
  encrypted reports continue to work as before.
- Existing vault browser local encryption, device passphrases and encrypted
  relay are preserved.

## Sections and pages

Navigation is grouped into the V1 sections. Existing screens are reused:

| Section | Pages |
| --- | --- |
| **Overview** | Overview, Telemetry |
| **Assistant** | Chat, Conversations, Voice, Tasks, Reminders, Approvals, Notifications, Progress |
| **Intelligence** | Memory, Knowledge graph, Decisions |
| **Agents** | Agents |
| **Automation** | Workflows, Proactive |
| **Infrastructure** | Devices, Cortex, Queue, Workers, MCP, Patches, Backup, Device |
| **Settings** | Providers, Routing, Local models, Embeddings, Google, Telegram, Privacy, Vault |

`Notifications` reuses the proactive notification inbox component.
`Devices` is the new unified device management page. Pages not listed above
from the original brief (for example a separate visual workflow editor or
entity explorer alias) are either inside an existing screen or remain follow-up
work; see [REMAINING_LIMITATIONS.md](REMAINING_LIMITATIONS.md).

## Streaming chat

`POST /api/chat/stream` verifies the owner session and proxies to gateway
`POST /v1/chat/stream` as server-sent events:

- `event: chunk` carries `{"type":"chunk","text":"..."}` text deltas.
- `event: done` carries the final turn metadata, `first_token_ms` and
  `elapsed_ms`.
- `event: error` carries a safe error label.

The Chat page appends chunks as they arrive and shows a **Cancel stream**
button while busy. Cancelling aborts the browser fetch; the proxy aborts the
upstream fetch; the gateway sink returns false and the provider stream stops.
If a provider does not support streaming, the gateway uses a single
non-streaming fallback response on the same request and never repeats a
potentially billable request after an uncertain failure. Partial tool calls
are never executed.

## Devices page

`GET /api/direct?path=/v1/devices` loads the unified registry. The offline and
stale rules, telemetry fields, owner confirmations and supported actions are
documented in [DEVICE_MANAGEMENT.md](DEVICE_MANAGEMENT.md). The page caches the
last successful dataset in browser storage and labels it with a timestamp and
a stale badge when X Core cannot be reached. Cortex values come from the live
mutual-TLS peer; when Cortex is offline the last-known authorized values keep
their timestamp and are marked `stale: true`.

## Local build and checks

```sh
cd dashboard
npm ci
npx tsc --noEmit
npm run build
```

Gateway routes used by the dashboard are allowlisted in
`dashboard/app/api/direct/route.ts`. To add a route, update the allowlist and
the OpenAPI contract:

```sh
cargo run --quiet -p jarvis-gateway --bin jarvis -- openapi > docs/openapi.json
```

## Vercel deployment

Set these project environment variables (server-side only):

- `SUPABASE_URL`, `SUPABASE_ANON_KEY`, `OWNER_ID`
- `JARVIS_GATEWAY_URL` (public HTTPS tunnel URL to X Core)
- `JARVIS_GATEWAY_TOKEN` (copy from `$XCORE_HOME/dashboard-token.json`)

Root directory: `dashboard`. No gateway token or provider key belongs in the
browser. See `docs/VERCEL_DASHBOARD.md` for the original deployment steps.
