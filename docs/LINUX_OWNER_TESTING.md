# Project-X Linux Owner Testing

This guide is the complete owner-test path for a Linux laptop. Run the
automated checks first, then the real owner scenarios. Report host evidence and
fixture evidence separately from live-service evidence. Never paste real keys,
vault values or private tokens into notes, screenshots, issues or commits.

## Requirements

- Linux x86_64 or aarch64, 2 GB RAM recommended (512 MiB is the floor for
  offline chat), 1 GB free disk, no root required for install.
- For a source checkout: Rust stable (`cargo`), a C compiler and `python3`.
  Prebuilt release packages need no compiler.
- `bash`, `curl`, `sha256sum`; optional `zstd` only to extract a `.tar.zst`
  package. `git` is needed only for source updates.
- One of: extracted Linux package (`jarvis-<version>-linux-x86_64.tar.zst`) or
  a fresh checkout of this repository.

## Installation

From a fresh checkout:

```bash
bash scripts/install-linux.sh
```

From an extracted release package:

```bash
tar --zstd -xf jarvis-*-linux-x86_64.tar.zst
cd jarvis-linux-x86_64
bash scripts/install-linux.sh
```

The installer checks architecture, available RAM and free space, verifies
`SHA256SUMS` for packages, builds the gateway only for a source checkout, keeps
all data in `~/.local/share/project-x` (or `$XCORE_HOME`; mode 700), installs the
`~/.local/bin/xcore` launcher, and runs first-run setup. It never uses `sudo`.
Required services and API keys can be added later: press Enter to stay offline for now and run `xcore setup`.

Installed commands:

| Need | Command |
| --- | --- |
| Install | `bash scripts/install-linux.sh` (or `xcore install` from a checkout) |
| Start | `xcore start` |
| Stop | `xcore stop` |
| Restart | `xcore restart` |
| Status | `xcore status` |
| Chat | `xcore` or `xcore chat "..."` |
| Diagnose | `xcore diagnose` |
| Configure | `xcore configure` (alias `xcore setup`) |
| Dashboard | `xcore dashboard` or `xcore dashboard stop` |
| Backup | `xcore backup [file]` |
| Restore | `xcore restore /path/to/backup.json` |
| Update | `xcore update` (source checkout: fast-forward pull and rebuild; package: see below) |
| Uninstall | `xcore uninstall` (keeps data) or `xcore uninstall --purge` |
| Migrate to A10 | `xcore migrate-export > migration.json` |

To update a package install, extract the newer package and run its
`scripts/install-linux.sh`. Personal data stays in `$XCORE_HOME`. To roll back,
extract the previous package and run its installer; if needed restore the last
`xcore backup` file.

## First startup and onboarding

```bash
xcore start
xcore status
xcore doctor
```

`xcore setup`/`xcore configure` asks for each required service and turns it
on where it can: the Groq API key, a Telegram bot token, Supabase dashboard
settings, Supabase backup and sync with encrypted relay credentials, an
embedding GGUF path or loopback URL (it starts `llama-server --embedding` and
activates the index), a Whisper model and voice settings, `mcp.json`, a Google
OAuth client ID, and a private LAN IPv4 address. It copies `mcp.json` into the
private data directory, resumes the morning brief, checks laptop tools, and
builds and starts the dashboard preview by default. Leave a value empty or
type `off` to stay offline and add it later. Stored settings are written to
`$XCORE_HOME/env.sh` mode 600. With Supabase values, setup also writes
`dashboard/.env.local` mode 600 and creates the dashboard gateway token. After
start, setup checks the cloud switch, `jarvis google accounts` (active account
with refresh access), `jarvis mcp list` for each usable MCP server,
`jarvis nodes`, Telegram `getMe`, Supabase auth settings and the dashboard
gateway token, Supabase `backup_owner` for backup and relay, voice tools plus
`jarvis voice status`, and the LAN interface plus gateway listener; it reports
a service as set up only when its check passes. At the end, setup lists
required services that are still missing and lets you continue in offline mode. Run `xcore diagnose` (alias for `xcore doctor`) to
see gateway, model, provider, Google, Telegram, dashboard and worker status.
Services are never enabled silently. The full setup also requires the second
A10; setup reports it paired only when `jarvis nodes` lists a node, and the
build is not wired into chat yet. A local chat model and the Linux coding
worker are optional; the worker can be set up later.

## Offline chat

```bash
xcore chat "calculate 24 * 7"
xcore chat "what is in my notes about dentist"
```

Expected: local calculation returns a durable `done` task with result `168`.
Memory search works without network. If cloud mode is off, no external request
is made. In interactive chat, `/status`, `/tasks`, `/reminders`, `/nodes`,
`/jobs` and `/doctor` print plain text, not raw JSON.

## Personal memory testing

Use the synthetic sequence in `docs/OWNER_PRETEST_LINUX.md`, section 3:

1. `xcore chat "Remember that I chose Rust because my A10 has limited RAM."`
2. `xcore chat "Why did I choose Rust?"`
3. `xcore chat "Why did I choose a memory-efficient programming language?"`
4. `xcore chat "Actually, there was another reason. I wanted a small binary."`
5. `xcore chat "What were my reasons for choosing Rust?"`
6. `xcore chat "When did I originally tell you that?"`
7. `xcore restart`, then repeat the questions.

Expected: both reasons are recalled with the original timestamp/source, and
provider/model changes do not delete or hide the recorded memory. Vault values
must never appear in prompts, replies, logs or context packets.

## Provider configuration

BYOK only. Add keys to `$XCORE_HOME/env.sh` with hidden input or `xcore
configure`; never pass keys as shell arguments. After changing any key, model,
routing preference, role assignment or offline-only setting, call `xcore
restart` if you edited the env file, or use the dashboard/routing commands for
live changes. The running cloud worker rechecks authorization immediately
before each outbound request. See `docs/OPERATIONS.md` for the full variable
list (for example `JARVIS_GROQ_KEY` and `JARVIS_CLOUD_MODE=off`).

Test: switch to offline-only, confirm cloud requests are refused; switch back
and confirm an authorized provider is used. Remove a provider while work is
queued and confirm queued work does not call it. Use manual routing to confirm
there is no automatic fallback to another provider.

## Local Qwen installation

Local inference uses a llama.cpp-compatible server and a GGUF file. Basic
installation does not download any model. After the fine-tuned artifact is
available, verify its published SHA-256, put it in a private directory, start a
local server on loopback, and point X at it with the documented local endpoint
and model variables in `docs/OPERATIONS.md`. Exact install commands for the
final Qwen2.5-0.5B-Instruct fine-tune and Stage 14 evaluation commands are in
`docs/OPERATIONS.md` (search for "Qwen" and "Stage 14"). The smoke-test path
also accepts a compatible public GGUF when you choose to download one.

## Embedding model setup

Embeddings are required in the full setup. Use a local llama.cpp-compatible
embedding model with `llama-embedding` (384-dimensional candidates are
supported), or an explicitly authorized cloud embedding provider when
offline-only mode is off. Chunks keep
provider/model/revision metadata and each embedding index is independent.
Rebuild or delete an index after a model change; exact and full-text search
remain available throughout. See "Embeddings" in `docs/OPERATIONS.md`.

## Google OAuth setup

1. Create a Google Cloud project and OAuth client of type "Desktop app" with
   the minimum scopes X requests.
2. Run `xcore google` and follow the incremental authorization prompts. Use a
   disposable test account for owner testing.
3. Never paste client secrets, refresh tokens or access tokens into chat.

Test calendar approval end to end: ask X to find a free hour tomorrow and block
it for Khan Designs. X must show absolute start/end, time zone, calendar and
attendees before approval, recheck availability before writing, create exactly
once, read back the event and reject stale/changed approval. If the slot becomes
occupied, X stops and proposes a new slot with fresh approval. Test token
refresh, revocation, account switching and expired-token recovery in the
dashboard Google page. Live Google tests require your own client and account.

## Telegram setup

Create a test bot with `@BotFather`, put `JARVIS_BOT_TOKEN` in `$XCORE_HOME/env.sh`
mode 600, run `xcore restart`, then pair with a private hidden PIN prompt
(`read -rs -p 'New PIN: ' PIN`). Only the paired owner chat is accepted. Test
text, authorized voice notes, approvals, denials, `/status`, `/tasks`, reminders
and asynchronous result delivery. Bot tokens and vault values must never appear
in Telegram messages.

## Dashboard access

Direct mode automatically starts a loopback dashboard server when the dashboard
dependencies are installed. Follow `docs/OWNER_PRETEST_LINUX.md` section 5 for
the automated fixture browser test and manual owner setup with a disposable
Supabase project. Remote mode uses the Supabase transport with authenticated
owner access, encrypted commands, replay protection and authoritative SQLite
state on the gateway; the token and vault stay server-side. Run:

```bash
cd dashboard
npm ci
npm run build
npx playwright test direct.spec.ts
```

## Supabase setup

Required encrypted backup, dashboard transport and encrypted relay. Apply both migrations in
`supabase/migrations/`, create the owner Auth user, then put the project URL,
anon key and owner UUID in `dashboard/.env.local` mode 600. Never use the
service-role key in the dashboard. Backup credentials and encryption keys stay
outside prompts/logs and must be restored or reauthorized explicitly. Verify
with `docs/OWNER_PRETEST_LINUX.md` and the backup section below.

## Worker setup

Follow `docs/OWNER_PRETEST_LINUX.md` section 6. A worker runs only on an
approved task, uses a disposable checkout under an approved repository path,
has network disabled by default, and never pushes or deploys. Run one worker
with `python3 tools/worker/daemon.py ... --once`; `tests/worker` covers isolation
and failover. Two workers can be started with different `--name` values to test
lease renewal, heartbeat loss and reassignment.

## End-to-end acceptance scenarios

Use synthetic data only:

1. Run the 16-step offline durability scenario in `docs/OWNER_PRETEST_LINUX.md`
   (or `offline_acceptance_scenario_survives_restart_and_recovers` as the
   automated equivalent).
2. Run the calendar scenario above and deny one approval, then approve a fresh
   one.
3. Run the natural-language application requests listed in the final RC prompt
   with controlled fixtures: free-hour block, latest invoice email, client reply
   draft, proposal search, approved document summary, spreadsheet range update,
   follow-up task, contact lookup, presentation read, GitHub issues and failed
   workflow diagnosis. Ordinary use must not require tool names, JSON arguments,
   account IDs or database commands.
4. Restart the gateway mid-queue and confirm task IDs/retry states survive,
   cancelled work never executes and verified results are delivered once.

## Troubleshooting

- `xcore status` not ready: run `xcore doctor`, then inspect
  `$XCORE_HOME/gateway.log`.
- `xcore: command not found`: add `$HOME/.local/bin` to `PATH` and reopen the
  shell, or run `bash scripts/install-linux.sh` again.
- Port 8765 in use: set `JARVIS_PORT` in `$XCORE_HOME/env.sh`, restart, and use
  the same port for the dashboard/API.
- Browser test fails for missing system libraries: install Chromium's Linux
  dependencies with your package manager or use the manual dashboard flow.
- Worker refuses network isolation: the host blocks user namespaces. Use the
  documented synthetic `network: true` exception only for a disposable checkout.

## Logs, backup, restore, uninstall

- Logs: `$XCORE_HOME/gateway.log`, `$XCORE_HOME/dashboard.log`; database:
  `$XCORE_HOME/jarvis.db`. Logs contain no vault values.
- Backup: `xcore backup` writes `$XCORE_HOME/backups/jarvis-<time>.json`, mode
  600. It contains approved personal data (memory, facts, decisions, task
  history) and no vault values, credentials or keys. For encrypted cloud backup,
  use the Supabase sync flow; restore always requires explicit action.
- Restore: stop external integrations, run `xcore restore /path/to/backup.json`
  into a fresh install or data directory, then review tasks, approvals and
  credentials. Pending work becomes cancelled history; restore never revives
  expired leases, vault values or silently repeats writes.
- Uninstall: `xcore uninstall` stops X and removes the launcher but keeps data.
  `xcore uninstall --purge` additionally deletes `$XCORE_HOME`.

## Migration to Galaxy A10

See `docs/LINUX_TO_A10_MIGRATION.md`. After migration the A10 is authoritative;
the laptop may become an optional coding worker with a new worker enrollment. This is optional and can be set up later.
