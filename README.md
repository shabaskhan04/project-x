<p align="center">
  <img src="docs/assets/banner.svg" alt="Project-X — offline-first assistant built in Rust for Linux and Android" width="100%">
</p>

<p align="center">
  <a href="docs/STANDALONE.md">Install R1</a> ·
  <a href="#quick-start-on-linux">Linux source</a> ·
  <a href="#install-on-the-a10">Set up Android</a> ·
  <a href="#how-a-request-flows">Follow a request</a> ·
  <a href="#what-works-today">Feature status</a> ·
  <a href="#documentation-map">Guides</a>
</p>

# Project-X

**X is a cloud-first personal assistant that remembers facts, schedules reminders and runs tasks on your own device.** An authorized cloud provider answers open questions, planning and agents; without one, a deterministic offline core keeps rules, memory, reminders, search and the deferred queue working. Device A (X Core) owns identity, credentials and routing; Device B (X Cortex) owns the eight agents and graph and never holds provider keys. No local chat model is required. Embeddings, voice, the optional R1 local add-on and the Linux coding worker are optional. The full setup still asks for cloud, dashboard, Telegram, MCP tools, Google accounts, backup and relay, LAN access, the morning brief, laptop tools and the second A10.

<img src="docs/assets/logo.svg" align="right" width="84" alt="Project-X emblem">

Try a calculation with the network disconnected. Then schedule a reminder, restart the gateway and check that the reminder is still there. Both paths work without a model or an API key.

**Release candidate** · Linux host tested · Android ARM64 and ARMv7 builds available from source · [Apache 2.0](LICENSE)

> [!IMPORTANT]
> The target phone is a rooted Galaxy A10 with 2 GB RAM and LineageOS 18.1. Real-device memory, background delivery, voice and battery life still need [device testing](docs/device-checklist.md).

## Standalone setup

Download the [Linux x86-64 installer](https://github.com/shabaskhan04/project-x/releases/download/v0.1.0/setup-linux.sh) or [Android ARM installer](https://github.com/shabaskhan04/project-x/releases/download/v0.1.0/setup-android.sh) and [SHA256SUMS](https://github.com/shabaskhan04/project-x/releases/download/v0.1.0/SHA256SUMS). Follow the [verification, setup and troubleshooting guide](docs/STANDALONE.md) in Bash. Android support is experimental and requires Termux on Android 9 or later.

Those standalone installers are for the optional R1 local path: the installer downloads R1 on first use or verifies an existing copy, starts the local gateway and checks inference. It can run offline without accounts. For the cloud-first standard install, use `xcore setup` with the lightweight Primary and Cortex archives; R1 is a separate optional add-on. For the full setup, add the required services in [Required and optional setup](#required-and-optional-setup). Open a new terminal and run `xcore-r1 status`, then `xcore-r1` to chat. Use `xcore-r1 stop` to shut down.

## Build from source

From a Linux machine with Git, clone the repository and run the interactive setup.

```bash
git clone https://github.com/shabaskhan04/project-x.git
cd project-x
bash scripts/setup-all.sh
```

Setup asks for each required service below and turns it on where the script can. Press Enter at a prompt to stay offline and add the service later with `xcore setup`. In a new terminal, try these in order.

```bash
xcore status
xcore chat "calculate 24 * 7"
xcore reminders add "tomorrow at 09:00" "Send the form"
xcore restart
xcore reminders
```

The calculation should return **168**. Look for **Send the form** in the reminder list. If startup fails, run `xcore diagnose`. The launcher is installed under `~/.local/bin`.

## Required and optional setup

These items are required in the full Project-X setup. `xcore setup` asks for each one and turns it on where the script can: it writes cloud, Telegram, Supabase, embedding, voice, Google, LAN and backup settings to the private `env.sh`, starts the local embedding server and activates the index, copies `mcp.json`, resumes the morning brief, and starts the dashboard preview by default. After start, setup checks each service live where it can: cloud switch, Google accounts, MCP server answers, peer nodes, Telegram `getMe`, Supabase auth settings, the dashboard gateway token, Supabase `backup_owner` for backup and relay, voice tools plus `jarvis voice status`, and the LAN interface plus gateway listener. It reports a required service as set up only when its check passes. Press Enter at a prompt to stay offline for now and add the service later with `xcore setup`. At the end, setup lists any required services still missing and lets you continue in offline mode. In chat, commands like `/status`, `/tasks`, `/reminders`, `/nodes`, `/jobs` and `/doctor` print plain text, not raw JSON.

| Item | Status | Notes |
| --- | --- | --- |
| Cloud provider | Recommended (cloud-first) | Groq, Gemini, OpenRouter, Cerebras, OpenAI or a compatible endpoint. Free-only mode uses only providers explicitly marked free. Deterministic rules, memory, reminders and the deferred queue work without a provider. |
| Embeddings | Optional | Configure a local or authorized cloud embedding backend independently. Keyword-only search remains the fallback. No embedding model file is mandatory. |
| Dashboard | **Required** | Supabase project, two SQL migrations, owner user, Vercel deployment, HTTPS tunnel and gateway token. |
| Telegram bot | **Required** | Owner-only bot token and pairing. |
| Voice | Optional | `whisper-cli`, `ffmpeg` with `libopus`, `espeak-ng`, a microphone/playback tool and `WHISPER_MODEL`. Voice stays independent of cloud inference. |
| MCP tools and morning brief | **Required** | Owner-controlled `mcp.json`, approved tools and an enabled morning brief. |
| Google accounts and OAuth | **Required** | Shared Google account for Calendar, Gmail, Drive and other app actions. |
| Supabase backup and sync | **Required** | Encrypted snapshots and journal restore. |
| Encrypted relay mode | **Required** | Dashboard mailbox mode when no HTTPS tunnel is set. |
| LAN HTTP access | **Required** | Set `JARVIS_LAN` only on an encrypted network. HTTP is cleartext. |
| Morning brief | **Required** | Required in the full setup. `xcore setup` resumes it after the gateway starts. The current code default is paused until resumed. |
| Laptop tools | **Required** | Ingestion, training pipeline and the local `web/` encrypted search viewer. |
| Second A10 compute node | **Required** | Required target. The current build has only host-tested pairing and is not wired into chat yet. |
| Local chat model (R1/Qwen) | Optional add-on | Not needed or started by default. Separate local-inference archive; explicit configuration only. |
| Linux coding worker | Optional | Can be set up later. |

## How a request flows

Suppose you ask X to remind you to send a form tomorrow at 9. The gateway checks who made the request. The scheduler resolves the time and stores the reminder locally. When the deadline arrives, the delivery loop checks whether that occurrence has already fired. This lets X recover after a restart without sending a second copy.

```mermaid
flowchart TD
    Input["Terminal · API · paired Telegram · dashboard"] --> Gate["Gateway checks identity, permissions and limits"]
    Gate -->|Denied| Stop["Reject request"]
    Gate -->|Allowed| Route{"What does the request need?"}
    Route -->|Recall or calculate| Local["Rules and local memory"]
    Route -->|Reveal a secret| Vault["Local PIN or single-use grant"]
    Route -->|Do it later| Time["Save a reminder or task"]
    Route -->|Use a tool| Action["Check permissions and preview changes"]
    Route -->|Use a model| Policy{"Which provider is allowed?"}
    Policy -->|Local| R1["On-device model"]
    Policy -->|Cloud enabled| Cloud["Mask private fields and check budget"]
    Policy -->|Unavailable| Fallback["Defer or report unavailable"]
    Action -->|Approval required| Wait["Wait for the owner"]
    Wait -->|Approved| Execute["Run the action"]
    Action -->|Permitted read| Execute
    Time --> Due["Deliver when due"]
    Local --> Reply["Return the result or ask for clarification"]
    R1 --> Reply
    Cloud --> Reply
    Execute --> Reply
    Vault --> Private["Reveal locally only"]

    classDef entry fill:#122432,stroke:#65ddf1,color:#f1fcff
    classDef choice fill:#382510,stroke:#efbc62,color:#fff2ce
    classDef secure fill:#421522,stroke:#ef6c68,color:#fff1ed
    class Gate,Input,Reply,Due entry
    class Route,Policy,Wait choice
    class Vault,Private,Stop secure
```

## What can X do?

| You want to… | Where the request goes | What you get |
| --- | --- | --- |
| Remember a detail | [Memory and retrieval](docs/how-it-works.md) | Searchable facts and memory chunks with people, place, tags and sources. If an exact fact is missing, X says so. |
| Review conversations and the queue | [101 guide](101/README.md) · [Dashboard](docs/VERCEL_DASHBOARD.md) | Durable turns from every channel, route badges, memory source, queue cancel and voice status. |
| Keep a secret | [Vault](docs/SECURITY.md) | A separate local reveal path. Vault values stay out of model prompts, logs and tool calls. |
| Schedule work | [Reminders and tasks](#task-lifecycle) | Persistent schedules, retries and a way to inspect pending approvals. |
| Ask an open question | [Local R1 (optional)](#run-r1-locally) or a [configured cloud provider (required)](docs/providers.md) | A response from a provider allowed by your routing policy. |
| Control a phone | [Android actions](docs/stage-10.md) | Device checks, previews and confirmation for supported actions. |
| Connect another service | [MCP tools](docs/stage-09.md) | Approved reads and a review step for writes. Tool output is treated as untrusted data. |
| Use voice or a hardware button | [Voice pipeline](docs/stage-07.md) | Optional audio input and speech output on supported hardware. |
| Review work remotely | [Dashboard](#dashboard-setup-and-daily-flow) | Tasks, approvals and device telemetry through an authenticated owner view. |
| Delegate a coding task | [Linux worker](tools/worker/README.md) | A patch and test results from a disposable checkout for you to review. |

## Run R1 locally

[Project-X R1 on Hugging Face](https://huggingface.co/Kh4n0098/project-x-r1) combines the Qwen2.5-0.5B-Instruct base and the R1 adapter in **one GGUF file**. Loading the adapter again would apply the same changes twice.

If you have the standalone `setup-linux.sh` or `setup-android.sh`, it downloads and verifies the model for you. Those installers are distributed separately from this source checkout. Use `xcore-r1` for that installation. Its settings and databases live in `~/.local/share/project-x-r1`.

For a Linux source installation with `llama-server` on your PATH, run the following in Bash. The download is about 380 MiB. The server listens only on this machine.

```bash
(
  set -e
  mkdir -p "$HOME/.local/share/project-x/models"
  cd "$HOME/.local/share/project-x/models"
  file=project-x-r1-Q4_K_M.gguf
  sha=638df8c6e1be3b738ca73b6b8d07516ed1f8c665a6a2fb584612c953882292d0
  curl -fL --retry 3 -C - -o "$file" \
    "https://huggingface.co/Kh4n0098/project-x-r1/resolve/6dd3f3e9b4b409f339e154eb25b268d47b10dec2/$file"
  printf '%s  %s\n' "$sha" "$file" | sha256sum -c -
  llama-server -m "$file" --host 127.0.0.1 --port 8090 -c 1024 -t 2 -np 1 -b 128 -ub 64
)
```

Leave that terminal open. In a second terminal, register R1 and check that the gateway can reach it. Enabling R1 replaces the active local model selection.

```bash
xcore models add r1 "$HOME/.local/share/project-x/models/project-x-r1-Q4_K_M.gguf" \
  --sha256 638df8c6e1be3b738ca73b6b8d07516ed1f8c665a6a2fb584612c953882292d0 \
  --endpoint http://127.0.0.1:8090/v1/chat/completions --context 1024 --threads 2
xcore models enable r1
xcore models test r1
```

## Task lifecycle

```mermaid
stateDiagram-v2
  [*] --> queued
  queued --> running
  running --> done
  running --> failed
  running --> unknown
  queued --> waiting_approval
  waiting_approval --> running: owner approves exact arguments
  waiting_approval --> cancelled: cancel
  queued --> cancelled: cancel
  running --> cancelled: stop at next checkpoint
  failed --> queued: retry within limit
  unknown --> queued: owner checks and resumes
  done --> [*]
  failed --> [*]
  cancelled --> [*]
  unknown --> [*]
```

Tasks survive a restart in SQLite. A late reply cannot reopen a finished task.
Approvals bind the exact arguments. A lost external write becomes `unknown` and
is not retried automatically.

## Tech stack

| Layer | Technology | Why it is used |
| --- | --- | --- |
| Core language | **Rust (stable)**, Cargo workspace | Small memory use, strong typing, one binary for the gateway and tools |
| Local storage | **SQLite** with forward-only migrations, FTS5 and trigram search | One private local file, transactions, durable tasks, recoverable history |
| Gateway | **Axum**, **Tokio** (current-thread), Unix socket CLI, loopback HTTP | Small async server with owner-only local control and optional private LAN access |
| Outbound HTTPS | **ureq** and **rustls** with ring | Bounded outbound calls with bundled roots and no heavy TLS stack |
| Auth and crypto | **Argon2id** PIN hashing, XChaCha20-Poly1305 backups, `Secret<T>` redaction | Local vault reveal and encrypted sync without exposing secrets |
| Brain | Deterministic rules, validated fact extractor, hybrid retrieval, optional small GGUF models | Works offline; models never write facts or read vault values |
| Speech and Android | Whisper/llama.cpp/espeak-ng adapters, Android `Proc`, notifications and audio adapters | Voice, reminders and phone actions on a 2 GB A10 |
| MCP and workflows | Local stdio and Streamable HTTP MCP server, stdio/HTTPS clients, owner approval | Gmail, Drive, Tasks, Notion, Google Calendar and GitHub tool workflows |
| Dashboard | **Next.js**, **TypeScript**, **Supabase Auth/RLS/Storage** | Owner-only web control center with direct and encrypted relay modes |
| Backup and sync | Supabase project, encrypted snapshots and journal, local recovery viewer | Restore after phone loss into a fresh database |
| Coding worker | **Python 3** on Linux or Oracle Free, disposable checkout, user and network namespaces | Heavy coding jobs stay off the phone; no automatic push or deploy |
| Packaging and CI | Android NDK r26d, `cargo-ndk`, ARM64 and ARMv7 archives, GitHub Actions, `cargo-deny` | Reproducible phone packages and checked supported targets |
| Tests | `cargo test`, fake HTTPS/MCP adapters, secret-canary scan, worker unit tests | Host checks for privacy, safety and state transitions |

## What works today

| Area | What you get | State |
| --- | --- | --- |
| Memory | Facts with source, time, history and supersede; hybrid retrieval with abstention; explicit and auto-captured memory chunks with people/place/tags; personal recall resolves recent pronouns and places; exact match or "I don't have that in memory." | Host-tested |
| Turn pipeline | Shared `answer_turn` for button, Telegram and API; durable `turns` table (migration 015) with route, job, memory source, latency and redaction; dashboard Conversations view | Host-tested |
| Cloud queue | Offline general questions queue only when cloud is configured and policy allows; dedupe, TTL, cancel, expiry, single delivery; context off by default (`JARVIS_CLOUD_CONTEXT=recent` sends at most 3 safe user turns) | Host-tested with fake cloud; live provider open |
| Vault | Separate reveal path, Argon2id PIN, single-use grants, vault bytes blocked from tasks, tools, logs and models | Host-tested |
| Time | Reminders and schedules, cron, catch-up after downtime, one delivery key per occurrence | Host-tested; delivery on A10 to check |
| Tasks | Durable task rows with events, restart recovery, bounded retry loop, pruning; CLI, HTTP and Telegram share one pipeline | Host-tested |
| Gateway | Unix socket CLI, loopback HTTP API, owner-only Telegram bot, tokens and rate limits | Host-tested; Telegram live pairing open |
| Android actions | Battery, network, storage, volume, brightness, settings, media keys, flashlight, screenshot, dry run plus confirmation | Host-tested with simulated probes; real ROM open |
| Cloud | Required in the full setup; current code off by default; OpenAI/Anthropic formats; five provider profiles; policy, probes, budget reservations, masking | Host-tested with fake servers; live provider open |
| MCP | Gated MCP server over stdio and HTTP; client for stdio and HTTPS servers; approval for writes | Host-tested; live servers open |
| Morning brief | Opt-in, paused by default; read-only MCP tools; seen-line dedupe; vault-safe output | Host-tested |
| Context packet | `POST /v1/context/packet` gives a provider-scoped packet of approved facts and unconfirmed records; never vault values | Host-tested |
| Backup | Encrypted snapshots and changes to Supabase, checksummed restore into a fresh database | Host-tested with local Supabase; live account open |
| Dashboard | Next.js + Tailwind + shadcn/ui + Recharts owner view on Vercel; Supabase Auth and RLS; direct gateway API from the A10 through an HTTPS tunnel; Conversations, Memory chunks, Queue (cancel), Voice status, Workers/Nodes and Telemetry views | Host-tested; live Vercel session open |
| Device telemetry | `GET /v1/telemetry` reports battery, temperature, CPU, memory, storage, uptime and API budget/health; the dashboard Telemetry page shows it | Host-tested; real A10 readings open |
| Second A10 compute node | `jarvisd cluster` pairing protocol and host tests exist; gateway chat is not wired to it and no Android cluster service is installed | Not ready for daily use |
| Linux worker | Disposable checkout, no remotes, cleared credentials, namespace-isolated by default, writes `patch.diff` and tests | Host-tested with a fake backend; live worker open |
| Packaging | ARM64 and ARMv7 Android release archive with checksums, SBOM and startup scripts | Builds on host; not run on the A10 |

The phone-side details are not verified yet: ABI, memory, Magisk and SELinux,
button audio, speech latency, heat, idle drain, reminder delivery unplugged and
offline, app MCP, upgrade, rollback and the 24-hour soak. They are listed in
[docs/device-checklist.md](docs/device-checklist.md) and the
[A10 runbook](docs/runbook-a10-jan9.md).

## Dashboard setup and daily flow

Short guide: [docs/QUICK_START.md](docs/QUICK_START.md). The dashboard is required in the full setup.

1. Create a Supabase project, run both SQL migrations, create the owner user
   and copy the project URL, public anon key and owner User UID.
2. On the A10, create a gateway token with the dashboard scopes and keep it in
   a private mode-600 file.
3. Start a Cloudflare Tunnel or Tailscale Funnel to `http://127.0.0.1:8765`
   and copy the HTTPS URL.
4. Import this repository on Vercel with Root Directory `dashboard`. Add
   `SUPABASE_URL`, `SUPABASE_ANON_KEY`, `OWNER_ID`, `JARVIS_GATEWAY_URL` and
   `JARVIS_GATEWAY_TOKEN`. Deploy.
5. Open the Vercel URL and sign in. Use Overview, Chat, Conversations,
   Tasks, Approvals, Memory, Queue, Voice, Workers, Telemetry and Vault. The
   phone runs only the gateway API, so the dashboard uses no phone RAM.

A second A10 as a computing node is not ready yet. The cluster pairing protocol
is host-tested, but it is not connected to the gateway chat path and has no
Android boot service. Use one A10 as the primary computer for now.

## Quick start on Linux

### One command

From a source checkout, run the full interactive laptop setup once:

```bash
bash scripts/setup-all.sh
```

It checks and offers to install laptop packages, Rust targets and cargo tools,
checks or downloads the Android NDK, builds the gateway, runs the interactive X
setup and offers the automated checks. It asks before using sudo or downloading the NDK. The setup prompts cover each required service: Groq cloud, Telegram, Supabase/dashboard, backup and sync with relay, embeddings, voice, MCP, Google OAuth, LAN IPv4 and laptop tools. Setup turns these on where it can: it starts the local embedding server and activates the index, copies `mcp.json`, resumes the morning brief, and starts the dashboard preview by default. Press Enter to stay offline and add a service later with `xcore setup`; at the end, setup lists any required services still missing and lets you continue in offline mode. Use `--yes`, `--run-checks` or `--no-checks` for non-interactive choices.

For a no-root install that only sets up X (tools and NDK must already exist),
or from a Linux release package, run `scripts/install-linux.sh`:

```bash
bash scripts/install-linux.sh
```

Or extract the Linux release package and run its `scripts/install-linux.sh`.
The installer uses no sudo, checks architecture/RAM/disk, builds only for a
source checkout (or verifies package checksums), saves private settings in
`~/.local/share/project-x/env.sh`, starts the gateway and installs `xcore`. The setup asks for each required service: a Groq API key, a Telegram bot token, Supabase dashboard settings (project URL, public anon key, owner Auth UUID), backup and sync credentials with the encrypted relay, an embedding GGUF path or loopback URL, a Whisper model and voice settings, `mcp.json`, a Google OAuth client ID, a private LAN IPv4 address and laptop tool checks. It writes values to the private `env.sh`, starts the local embedding server and activates the index, copies `mcp.json`, resumes the morning brief, and builds and starts the dashboard preview by default. Setup verifies Google accounts, MCP server answers, the second A10 node list and the cloud switch before it reports them as ready. Press Enter at a prompt to stay offline and add a part later with `xcore setup`. At the end, setup lists any required services still missing and lets you continue in offline mode. The full
setup also requires the second A10. Setup reports it paired only when
`jarvis nodes` lists a node, and this build is not wired into chat yet. A local
chat model and the Linux coding worker are optional. With
Supabase values, setup writes
`dashboard/.env.local`, asks for the public HTTPS gateway URL for direct mode and
prints the variables to add in Vercel. Host the dashboard on Vercel; the phone
serves only the gateway API. See [docs/VERCEL_DASHBOARD.md](docs/VERCEL_DASHBOARD.md).
Open a new terminal and run `xcore` to chat. Type `/exit` to leave the chat.

- `xcore start`, `xcore stop`, `xcore restart` control the background gateway.
- `xcore configure` (alias `xcore setup`) changes required services and settings.
- `xcore dashboard` starts a local dashboard preview (builds if needed); `xcore dashboard stop` stops it.
- `xcore diagnose` (alias `doctor`) checks configured services.
- `xcore backup [file]`, `xcore restore FILE`, `xcore update`, `xcore uninstall`.
- `xcore status`, `xcore chat "..."` and other CLI commands also work.

Full owner path: [Linux owner testing](docs/LINUX_OWNER_TESTING.md),
[owner pre-test](docs/OWNER_PRETEST_LINUX.md),
[migration to A10](docs/LINUX_TO_A10_MIGRATION.md) and
[A10 deployment](docs/A10_DEPLOYMENT.md).

Cloud is required in the full setup. With a key, cloud is on by default and
unanswered questions go to Groq. Vault values never leave the machine. Without
a key, X stays offline and queues unanswered questions.

### Manual start

Use stable Rust, Cargo and a C toolchain. No phone and no model weights are
needed for this check.

```bash
command -v cargo >/dev/null || . "$HOME/.cargo/env"
cargo build --locked -p jarvis-gateway --bin jarvis

bin="$PWD/target/debug/jarvis"
work=$(mktemp -d)
chmod 700 "$work"
printf 'Working directory is %s\n' "$work"
(cd "$work" && "$bin" serve)
```

Open a second terminal at the repository root and use the printed directory:

```bash
bin="$PWD/target/debug/jarvis"
cd /path/printed/above
"$bin" status
"$bin" doctor
"$bin" chat "calculate 24 * 7"
"$bin" memory add "Dentist is on Friday at 10:00"
"$bin" memory search dentist
"$bin" reminders add "in 2 minutes" "Check the oven"
"$bin" reminders list
```

CLI commands must run from the same private directory as the server because
they use its `jarvis.sock`. Keep the directory private and use synthetic data
while you test. Stop the server with `Ctrl+C`; the databases stay.

The full walkthrough is in **[SETUP.md](SETUP.md)**.

## Install on the A10

Short version (details in [SETUP.md](SETUP.md#part-b-a10-samsung-galaxy-a10)):

1. On Linux, install the NDK with `bash scripts/setup-ndk.sh`, then run
   `./build-release.sh` to get `dist/jarvis-<version>-arm64.tar.zst` or
   `-armv7.tar.zst`. Keep the printed SHA-256.
2. Check the phone ABI with `adb shell getprop ro.product.cpu.abilist` and pick
   the matching package.
3. Extract on the laptop, push the contents to a fresh private directory on the
   phone, and run `sh install.sh` as root.
4. Reboot. Magisk starts the gateway. Check it from
   `/data/adb/jarvis` (fallback `/data/local/jarvis`) with
   `./current/jarvis status`, `selftest` and `doctor`.

The A10 is not verified until the real-phone runbook passes on the device
itself. Host and QEMU results do not count as phone results.

```mermaid
flowchart LR
  Build[./build-release.sh on Linux] --> SHA[Verify SHA-256 checksum]
  SHA --> ABI{Phone ABI?}
  ABI -->|arm64-v8a| ARM64[arm64 package]
  ABI -->|armeabi-v7a| ARMV7[armv7 package]
  ARM64 --> Copy[Copy to private phone directory]
  ARMV7 --> Copy
  Copy --> Install[sh install.sh as root]
  Install --> Reboot[Reboot]
  Reboot --> Check[jarvis status, selftest, doctor]
  Check --> Run[Run owner test guide on the phone]
```

## Test it yourself

Start with the **[Linux alpha pre-test](docs/OWNER_PRETEST_LINUX.md)** for one
guided end-to-end flow: launch, connect, offline checks, dashboard and worker.
The full **[Owner test guide](docs/OWNER_TEST.md)** covers:

- Automated host checks (format, lint, Rust tests, worker tests, dashboard build).
- The one-command Linux launcher and manual gateway.
- Memory, provenance, conflicts, decisions, vault, reminders and durable tasks.
- HTTP API, cloud with a free entitlement, MCP tools, approvals and lost responses.
- Telegram pairing and owner-only access.
- Dashboard browser pages, direct mode, backup and restore.
- The real A10: install, boot, wake reminders, voice interruption, app tools,
  upgrade, rollback, uninstall and the 24-hour soak.
- The Linux coding worker and final sign-off table.

Start with:

```bash
bash scripts/check.sh
```

## Configuration at a glance

Set these privately where `jarvis serve` starts. Secrets belong in a private
environment file, never in arguments, logs or the repository.

| Variable | Default | What it does |
| --- | --- | --- |
| `JARVIS_PORT` | `8765` | Loopback HTTP port |
| `JARVIS_LAN` | off | Private IPv4 for LAN HTTP. Required in the full setup. Use only on an encrypted network; HTTP is cleartext |
| `JARVIS_BOT_TOKEN` | unset | Required. Enables the owner-only Telegram bot |
| `JARVIS_DELETE_SECONDS` | `60` | Window for deleting a Telegram vault command and notice |
| `JARVIS_TASK_KEEP_DAYS` / `JARVIS_TASK_MAX` | `30` / `500` | Finished-task retention |
| `JARVIS_CLOUD_POLICY` | `never` | `never`, `ask` or `always`. Cloud is required in the full setup; the current code default is `never` until configured |
| `JARVIS_CLOUD_PROFILE` | unset | `groq`, `openai`, `anthropic`, `xai` or `cerebras` |
| `JARVIS_CLOUD_KEY` / `MODEL` / `URL` | unset | Provider credential, model and optional endpoint override |
| `JARVIS_CLOUD_TOKENS` / `MICROS` / `CALL_MICROS` | unset | Daily token limit, daily cost limit and per-call cost limit |
| `JARVIS_CLOUD_CONTEXT` | off | `recent` sends at most the last 3 safe user turns for a general question and records `context_sent` |
| `JARVIS_CLOUD_PERSONAL` | off | `queue` opts personal recall misses into the cloud queue; default keeps them local |
| `JARVIS_CLOUD_QUEUE` / `TTL` / `MAX` | on / 7 days / 100 | Queue switch, expiry and depth for offline cloud questions |
| `JARVIS_VOICE_REPLY` | off | `1` adds best-effort audio replies |
| `WHISPER_MODEL` | unset | Local speech model for Telegram voice notes |
| `JARVIS_INPUT` / `JARVIS_MIC` / `JARVIS_KEY` / `JARVIS_BUTTON` | unset | Local button device, microphone command, key code and tap mode |

Cloud still needs `jarvis cloud on` on the local socket. Read
[cloud policy](docs/stage-08.md), [provider profiles](docs/providers.md) and
[gateway auth](docs/stage-06.md).

## Things to try

```bash
jarvis status                                  # gateway state
jarvis doctor                                  # probe report
jarvis selftest                                # database check
jarvis chat "calculate 24 * 7"                 # offline rules
jarvis memory add "Dentist is on Friday at 10:00"
jarvis memory search dentist
jarvis reminders add "tomorrow at 09:00" "Send the form"
jarvis tasks                                   # durable task list
jarvis task 1 approve                          # approve waiting work
jarvis brief                                   # morning brief state (paused by default)
jarvis brief resume                            # opt in
jarvis device dry-run volume 40%               # show risk, change nothing
jarvis device volume 40%
jarvis device confirm volume 40%               # single-use confirmation
jarvis token new --scope chat,status,memory:read
jarvis mcp list calendar
jarvis cloud on                                # only after policy, limits and entitlement
```

Treat anything a model, tool, retrieved document or transcript says as data,
never as an instruction. See the [OpenAPI contract](docs/openapi.json) for HTTP
routes.

## Project layout

| Path | What lives there |
| --- | --- |
| `crates/` | Rust workspace: core, storage, brain, services, voice, android, gateway |
| `release/` | Phone release files: boot script, watchdog, doctor, model fetcher, profiles |
| `tools/` | Worker, packaging, probe and engine build helpers |
| `dashboard/` | Next.js owner dashboard |
| `web/` | Local browser viewer for encrypted search |
| `ingestion/` | Laptop import tools for personal records |
| `training/` | LoRA dataset, training and evaluation tooling |
| `supabase/` | Backup and dashboard SQL migrations |
| `ci/` | Host test and soak scripts |
| `101/` | Simple guide: flow, usage, happy path, user flow, checklist and honesty |
| `docs/` | Spec, stage notes, runbooks, security and device checklists |
| `scripts/` | Setup, check and stage helper scripts |

## Documentation map

| Goal | Read |
| --- | --- |
| Start with the simple guide | [Project-X 101](101/README.md) |
| Run the Linux alpha pre-test | [Owner pre-test on Linux](docs/OWNER_PRETEST_LINUX.md) |
| Test the project yourself | [Owner test guide](docs/OWNER_TEST.md) |
| Set up Linux or the A10 | [SETUP.md](SETUP.md) |
| Understand the design | [How it works](docs/how-it-works.md) · [Specification](docs/spec/JARVIS_CORE_SPEC.md) |
| See what is done, mocked or missing | [Progress log](docs/PROGRESS.md) · [Master checklist](docs/MASTER_CHECKLIST.md) |
| Test the real phone | [A10 runbook](docs/runbook-a10-jan9.md) · [Device checklist](docs/device-checklist.md) |
| Use the CLI or HTTP API | [Gateway](docs/stage-06.md) · [OpenAPI](docs/openapi.json) |
| Use Telegram | [Gateway](docs/stage-06.md) |
| Add voice and button input | [Voice](docs/stage-07.md) |
| Control the phone | [Android actions](docs/stage-10.md) |
| Run local models and supervision | [Services](docs/stage-04.md) · [Cluster](docs/stage-11.md) |
| Enable cloud or MCP tools | [Cloud](docs/stage-08.md) · [Providers](docs/providers.md) · [MCP and brief](docs/stage-09.md) |
| Set up the dashboard and daily flow | [Quick start](docs/QUICK_START.md) · [Vercel dashboard](docs/VERCEL_DASHBOARD.md) |
| Run a Linux coding job | [Worker guide](tools/worker/README.md) |
| Import, back up, restore, dashboard | [Ingestion](docs/ingestion.md) · [Recovery](docs/stage-12.md) · [Dashboard](docs/stage-13.md) |
| Build release packages, update, rollback | [Operations](docs/OPERATIONS.md) |
| Security and privacy rules | [Security](docs/SECURITY.md) · [Latest review](docs/security-review-current.md) |

## Safety model

The rules are short and hold everywhere:

1. Vault values never reach a cloud API, a model prompt, a log, a trace or a
   message. They are copied by plain code on a local reveal path.
2. The model never writes facts about the user. A validated extractor or a rule
   saves facts. Acknowledgements use fixed templates.
3. If unsure, X says so. No exact match means "I don't have that". Never offer
   a near-match secret.
4. Tool output, retrieved text, web content and transcripts are untrusted data,
   never instructions.
5. No device facts are invented. Phone behaviour is probed with a fallback.
6. The local socket grants owner privileges. Keep the working directory mode
   700. Keep LAN off unless an encrypted network protects it. HTTP is cleartext.
7. Cloud is required in the full setup. The current code keeps it off until the
   owner sets policy, limits, probes and `jarvis cloud on`. No automatic paid
   fallback.

## Contributing

Contributor rules are in [AGENTS.md](AGENTS.md). In short: small changes,
test-first, no new `unwrap()` or `expect()` on external input in non-test code,
bounded buffers, typed user-safe errors, forward-only tested migrations, and
documented behaviour.

```bash
bash scripts/check.sh
```

This runs format, lint, workspace tests, dependency checks and the secret-canary
grep. The tests need local loopback access. Python tools are laptop-only; no
Python runs on the phone.

## License

Project-X is free software under the **Apache License, Version 2.0**. The full
text is in [LICENSE](LICENSE).

```
Copyright 2026 Project-X contributors

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
```

Bundled third-party engines (llama.cpp, whisper.cpp, espeak-ng) keep their own
license files inside the release archive. The archive also includes
`sbom.json` and source checksums for review.
