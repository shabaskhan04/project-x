# Stage 06 gateway

Build with `cargo build --locked --bin jarvis`. Run `jarvis serve` from a dedicated owner-controlled directory with mode 0700. Run clients from that same directory. The daemon uses jarvis.db, gateway.db, daemon.lock and jarvis.sock. The socket is mode 0600 and grants owner privileges. Protect the entire directory, including its parents and any backups. Use a single writer. The gateway database holds token hashes, pairing state, recent audit outcomes and a private retry queue. It is separate from portable exports and snapshots.

## HTTP

The loopback port defaults to 8765. Override with JARVIS_PORT. Optional JARVIS_LAN must be an explicit private IPv4 interface. Vault and admin routes reject LAN requests. HTTP is cleartext, including bearer tokens. Keep LAN off unless an encrypted network protects the connection. Never reuse a privileged token on LAN.

Create a token locally with `jarvis token new --scope chat,status`. Save the returned token privately and send it as an Authorization Bearer credential. The database stores SHA-256 digests of random 256-bit credentials. Up to 128 tokens, 60 requests per minute per token, 16 concurrent handler slots, 16 KiB bodies and five seconds for body reads. JSON errors contain error and id. Responses carry X-Request-Id. No request body logging. Vault reads record time and outcome, retaining 4096 entries.

See [OpenAPI](openapi.json) for routes, fields and scopes. Task routes use the `tasks` scope: `GET/POST /v1/tasks`, `POST /v1/tasks/run`, `POST /v1/tasks/prune`, `GET /v1/tasks/{id}` and `POST /v1/tasks/{id}/cancel|resume|approve`. A chat request creates a durable task row with the result, so the CLI, Telegram and the dashboard producer share one pipeline. The daemon recovers interrupted tasks at startup and runs ready chat tasks every 30 seconds. `POST /v1/tasks/run` runs one bounded pass on demand. Regenerate with `cargo run --quiet -p jarvis-gateway --bin jarvis -- openapi > docs/openapi.json`.

A calendar task uses `kind=calendar`, `title`, `when`, optional `duration_minutes` (15 to 480, default 30) and optional `server` (default `calendar`). It always starts in `waiting_approval`. After approval the runner writes through the configured MCP server and reads the event back. A lost write becomes `unknown` and is not retried automatically. See [Stage 09](stage-09.md) for the adapter contract. Fact paths take simple ASCII identifiers. Chat accepts text. Accept text/event-stream returns one reply event for the completed deterministic answer. Chat alone permits basic greetings, help and calculation. General brain commands also require memory:read, memory:write, time and status because Stage 05 can execute writes. Vault commands must use dedicated endpoints. Search uses Stage 02 ranking with lexical fallback when embeddings are unavailable. The daemon runs offline without a generation or embedding model. See [Stage 09](stage-09.md) for the MCP endpoint and transports.

Backup creates a private backup.db snapshot, including vault data. Move it to protected storage before another backup. Restore accepts confirm=true and a portable archive object via Stage 01 import, subject to the body cap and empty-store rules. Snapshot recovery is a separate offline operation. Purge requires explicit confirmation and clears gateway credentials as well as the main store. These two database operations are separate. Existing backup copies survive purge.

## CLI

Quote each multiword argument. Commands include `chat TEXT`, `say TEXT`, `status`, `doctor`, `selftest`, `memory add TEXT`, `memory search QUERY`, `reminders list`, `reminders add WHEN TEXT`, `reminders cancel ID`, equivalent schedules commands, `nodes`, `jobs`, `models list`, `sync now`, `export` and `purge --confirm`. Use Stage 03 time expressions. Say and sync report unavailable. Selftest checks database access. Models lists the active offline configuration.

Use protected non-terminal stdin for `pair` (6–12 digit PIN), `vault put LABEL` (UTF-8 value) and `vault get LABEL --confirm` (PIN). One terminal newline is removed. Protect stdout for credentials, reveals and exports. Never pass secrets in arguments. Use `vault list` for labels. Pair sets the local PIN and returns a random code. HTTP reveal is denied by default. Vault updates preserve aliases and invalidate outstanding grants. Every local reveal requires confirmation.

## Telegram

Set JARVIS_BOT_TOKEN privately before starting the daemon to enable outbound long polling. Send `/pair CODE` in a private bot chat within five minutes. Only the first owner can pair. Commands include /status, /help, /nodes, /reminders, /remind, /tasks, /approve ID, /resume ID, /cancel ID, /emergency with optional topic and /queue. Ordinary owner text goes through the offline brain. An approved chat task runs in the next task loop pass. Use a dedicated PIN. Telegram sees any PIN typed into a chat and deletion is best effort. Prefer local access for sensitive use.

`/vault LABEL PIN` requests immediate deletion of the incoming command and sends a temporary notice. Redeem once using `jarvis vault get LABEL --confirm --grant` locally. JARVIS_DELETE_SECONDS defaults to 60 and accepts 1 through 60. Grants expire from verification. Notice deletion is scheduled from delivery. No value enters a bot reply. Argon2id failures lock reveals for 30 seconds, doubling up to 3840 seconds. The console and status/doctor report an alert.

Input is limited to 1024 bytes, replies to 1024 characters. The poller claims each update before processing to avoid replaying writes. Crashes in that interval can lose a reply. The queue holds 256 jobs and retries up to eight times with backoff and server retry delays. Ambiguous delivery can duplicate a notice. Polling uses a dedicated blocking thread and never holds the database mutex during network waits.

Axum and current-thread Tokio provide the server. Hyper reuses that stack for Unix HTTP. Ureq uses rustls with ring for outbound HTTPS. Argon2 provides password hashing and getrandom supplies OS randomness. Check target memory cost before enabling polling on the phone.
