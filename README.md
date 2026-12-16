<p align="center">
  <img src="docs/assets/banner.svg" alt="Project-X banner" width="100%">
</p>

<p align="center">
  <img src="docs/assets/logo.svg" alt="Project-X logo" width="96" height="96">
</p>

<h1 align="center">Project-X</h1>

<p align="center"><strong>Your private Life OS, in your pocket.</strong></p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License: Apache-2.0"></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-stable-orange.svg" alt="Rust stable"></a>
  <a href="https://www.sqlite.org/"><img src="https://img.shields.io/badge/SQLite-local-003B57.svg" alt="SQLite"></a>
  <a href="https://nextjs.org/"><img src="https://img.shields.io/badge/Dashboard-Next.js-black.svg" alt="Next.js dashboard"></a>
  <img src="https://img.shields.io/badge/status-host--tested%20release%20candidate-yellow.svg" alt="Status: host-tested release candidate">
  <img src="https://img.shields.io/badge/platform-Linux%20%7C%20Android%20ARM64%20%7C%20ARMv7-lightgrey.svg" alt="Platforms">
</p>

Project-X is an offline-first personal assistant written in Rust. The assistant
is called **X**. It runs on a rooted Samsung Galaxy A10 with 2 GB of RAM and
LineageOS 18.1. The phone is the primary computer. It owns the memory, the
vault, the reminders and the task queue. The cloud is optional.

> **Status:** host-tested release candidate. The Rust workspace, tests and both
> Android packages build on Linux. No check has run on a real A10 yet. Read the
> [implemented, mocked and missing inventory](docs/PROGRESS.md) and the
> [owner test guide](docs/OWNER_TEST.md) before you rely on a feature.
>
> **Start here:** [Quick start: dashboard and daily use](docs/QUICK_START.md).
> The dashboard runs on Vercel. The A10 runs only the gateway API. A second A10
> as a computing node is **not ready** yet; see the quick start for the exact
> status.

---

## Table of contents

- [Why Project-X?](#why-project-x)
- [System flow](#system-flow)
- [How a request flows](#how-a-request-flows)
- [Task lifecycle](#task-lifecycle)
- [Tech stack](#tech-stack)
- [What works today](#what-works-today)
- [Dashboard setup and daily flow](#dashboard-setup-and-daily-flow)
- [Quick start on Linux](#quick-start-on-linux)
- [Install on the A10](#install-on-the-a10)
- [Test it yourself](#test-it-yourself)
- [Configuration at a glance](#configuration-at-a-glance)
- [Things to try](#things-to-try)
- [Project layout](#project-layout)
- [Documentation map](#documentation-map)
- [Safety model](#safety-model)
- [Contributing](#contributing)
- [License](#license)

---

## Why Project-X?

Most assistants send your life to someone else's server. Project-X starts from
the opposite side: the phone holds the truth, and the network is a tool you
choose.

- **Offline first.** Rules answer simple commands with no model and no network:
  reminders, exact recall, calculations, phone controls. If the network is
  gone, X still remembers, still schedules and still keeps your unfinished
  work.
- **The phone decides.** A model only proposes. The A10 validates, authorises,
  executes, verifies and records. Switching models does not change memory,
  approvals, tools or task state.
- **Secrets stay out.** A vault keeps passwords and codes away from prompts,
  cloud APIs, logs and messages. Values move only by plain code, on a local
  reveal path, with a PIN.
- **Zero-cost by default.** Cloud starts off. No profile upgrades a plan,
  falls back to a paid model or creates cloud resources. You enable each paid
  path yourself, with limits.
- **Unfinished work survives.** Chat, Telegram, the CLI and the dashboard share
  one durable task pipeline in SQLite. Restart the gateway and the work is
  still there.

The repository slug, crate names and CLI commands stay `jarvis` for
compatibility. See [the naming map](docs/PROJECT-X.md).

## System flow

```mermaid
flowchart LR
  You([You]) -->|button, voice, Telegram, CLI, HTTP| X[Project-X gateway on A10]
  X -->|rules, retrieval, tasks| DB[(SQLite on A10)]
  DB -->|vault, separate path| Vault[(Encrypted vault area)]
  X -.->|online and allowed| Cloud[Configured model API]
  X -.->|approved read tools| MCP[MCP tools]
  Laptop[Laptop / Oracle Free] -.->|optional coding worker| X
  DB -.->|encrypted backup| Supa[(Supabase)]
  Supa -.-> Dash[Owner dashboard on Vercel]
  Dash -.->|HTTPS tunnel, direct API| X
  A10B[Second A10 compute node] -.->|cluster protocol exists; not wired yet| X
```

The A10 validates every request, runs the rules, stores facts with sources and
times, and queues what it cannot do offline. The optional Linux worker takes
heavy coding jobs. The optional Supabase backup carries encrypted snapshots and
dashboard transport. Losing the cloud never stops local voice, memory or
reminders. More detail: [How it works](docs/how-it-works.md).

## How a request flows

```mermaid
flowchart TD
  A[Input from button, Telegram, CLI or API] --> B{Private or vault request?}
  B -->|yes| C[Local-only path with PIN or confirmation]
  B -->|no| D[Gateway checks owner, scope and limits]
  D --> E{Rule, retrieval or calculation?}
  E -->|yes| F[Answer locally from SQLite]
  E -->|no| G{Cloud enabled, allowed and entitled?}
  G -->|no| H[Queue or say it cannot answer yet]
  G -->|yes| I[Remove vault values and private patterns]
  I --> J[Send to configured provider]
  J --> K[Validate and restore placeholders locally]
  F --> L[Record task, event and result]
  C --> L
  H --> L
  K --> L
  L --> M[Show result in CLI, Telegram, API or dashboard]
```

No model call can read the vault. Tool output, retrieved text, web content and
voice transcripts are untrusted data, never instructions.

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
| Memory | Facts with source, time, history and supersede; hybrid retrieval with abstention; exact match or "I don't have that" | Host-tested |
| Vault | Separate reveal path, Argon2id PIN, single-use grants, vault bytes blocked from tasks, tools, logs and models | Host-tested |
| Time | Reminders and schedules, cron, catch-up after downtime, one delivery key per occurrence | Host-tested; delivery on A10 to check |
| Tasks | Durable task rows with events, restart recovery, bounded retry loop, pruning; CLI, HTTP and Telegram share one pipeline | Host-tested |
| Gateway | Unix socket CLI, loopback HTTP API, owner-only Telegram bot, tokens and rate limits | Host-tested; Telegram live pairing open |
| Android actions | Battery, network, storage, volume, brightness, settings, media keys, flashlight, screenshot, dry run plus confirmation | Host-tested with simulated probes; real ROM open |
| Cloud | Off by default; OpenAI/Anthropic formats; five provider profiles; policy, probes, budget reservations, masking | Host-tested with fake servers; live provider open |
| MCP | Gated MCP server over stdio and HTTP; client for stdio and HTTPS servers; approval for writes | Host-tested; live servers open |
| Morning brief | Opt-in, paused by default; read-only MCP tools; seen-line dedupe; vault-safe output | Host-tested |
| Context packet | `POST /v1/context/packet` gives a provider-scoped packet of approved facts and unconfirmed records; never vault values | Host-tested |
| Backup | Encrypted snapshots and changes to Supabase, checksummed restore into a fresh database | Host-tested with local Supabase; live account open |
| Dashboard | Next.js + Tailwind + shadcn/ui + Recharts owner view on Vercel; Supabase Auth and RLS; direct gateway API from the A10 through an HTTPS tunnel; Telemetry page with device data | Host-tested; live Vercel session open |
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

Short guide: [docs/QUICK_START.md](docs/QUICK_START.md).

1. Create a Supabase project, run both SQL migrations, create the owner user
   and copy the project URL, public anon key and owner User UID.
2. On the A10, create a gateway token with the dashboard scopes and keep it in
   a private mode-600 file.
3. Start a Cloudflare Tunnel or Tailscale Funnel to `http://127.0.0.1:8765`
   and copy the HTTPS URL.
4. Import this repository on Vercel with Root Directory `dashboard`. Add
   `SUPABASE_URL`, `SUPABASE_ANON_KEY`, `OWNER_ID`, `JARVIS_GATEWAY_URL` and
   `JARVIS_GATEWAY_TOKEN`. Deploy.
5. Open the Vercel URL and sign in. Use Overview, Chat, Tasks, Approvals,
   Telemetry and Vault. The phone runs only the gateway API, so the dashboard
   uses no phone RAM.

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
setup and offers the automated checks. It asks before using sudo or downloading
the NDK. Press Enter at the optional Groq, Telegram and Supabase prompts to skip
them. Use `--yes`, `--run-checks` or `--no-checks` for non-interactive choices.

For a no-root install that only sets up X (tools and NDK must already exist),
or from a Linux release package, run `scripts/install-linux.sh`:

```bash
bash scripts/install-linux.sh
```

Or extract the Linux release package and run its `scripts/install-linux.sh`.
The installer uses no sudo, checks architecture/RAM/disk, builds only for a
source checkout (or verifies package checksums), saves private settings in
`~/.local/share/project-x/env.sh`, starts the gateway and installs `xcore`. The
setup asks for optional parts: a Groq API key, a Telegram bot token, and
Supabase dashboard settings (project URL, public anon key, owner Auth UUID).
Press Enter to skip any part. With Supabase values, setup writes
`dashboard/.env.local`, asks for an optional public HTTPS gateway URL and
prints the variables to add in Vercel. Host the dashboard on Vercel; the phone
serves only the gateway API. See [docs/VERCEL_DASHBOARD.md](docs/VERCEL_DASHBOARD.md).
Open a new terminal and run `xcore` to chat. Type `/exit` to leave the chat.

- `xcore start`, `xcore stop`, `xcore restart` control the background gateway.
- `xcore configure` (alias `xcore setup`) changes cloud, Telegram or dashboard settings.
- `xcore dashboard` starts a local dashboard preview (builds if needed); `xcore dashboard stop` stops it.
- `xcore diagnose` (alias `doctor`) checks optional services.
- `xcore backup [file]`, `xcore restore FILE`, `xcore update`, `xcore uninstall`.
- `xcore status`, `xcore chat "..."` and other CLI commands also work.

Full owner path: [Linux owner testing](docs/LINUX_OWNER_TESTING.md),
[owner pre-test](docs/OWNER_PRETEST_LINUX.md),
[migration to A10](docs/LINUX_TO_A10_MIGRATION.md) and
[A10 deployment](docs/A10_DEPLOYMENT.md).

With a key, cloud is on by default and unanswered questions go to Groq. Vault
values never leave the machine. Without a key, X stays offline.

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

The full walkthrough, including optional features, is in **[SETUP.md](SETUP.md)**.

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
| `JARVIS_LAN` | off | Optional private IPv4 for LAN HTTP. Keep off unless an encrypted network protects it |
| `JARVIS_BOT_TOKEN` | unset | Enables the owner-only Telegram bot |
| `JARVIS_DELETE_SECONDS` | `60` | Window for deleting a Telegram vault command and notice |
| `JARVIS_TASK_KEEP_DAYS` / `JARVIS_TASK_MAX` | `30` / `500` | Finished-task retention |
| `JARVIS_CLOUD_POLICY` | `never` | `never`, `ask` or `always` |
| `JARVIS_CLOUD_PROFILE` | unset | `groq`, `openai`, `anthropic`, `xai` or `cerebras` |
| `JARVIS_CLOUD_KEY` / `MODEL` / `URL` | unset | Provider credential, model and optional endpoint override |
| `JARVIS_CLOUD_TOKENS` / `MICROS` / `CALL_MICROS` | unset | Daily token limit, daily cost limit and per-call cost limit |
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
| `docs/` | Spec, stage notes, runbooks, security and device checklists |
| `scripts/` | Setup, check and stage helper scripts |

## Documentation map

| Goal | Read |
| --- | --- |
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
7. Cloud is off until the owner sets policy, limits, probes and `jarvis cloud
   on`. No automatic paid fallback.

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
