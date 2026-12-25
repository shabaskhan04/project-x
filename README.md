# Project X

**Project X is a cloud-first personal assistant that remembers facts, keeps decisions, schedules reminders, runs agents and manages your devices. You bring your own cloud provider key (BYOK). Local conversational models are optional.**

Project X has two independent roles:

- **X Core (Primary, Device A)** owns identity, canonical memory, the vault, provider keys, routing, reminders, tasks, tools, the dashboard gateway and final replies.
- **X Cortex (Secondary, Device B)** runs eight specialized agents, the knowledge graph, research, reflection and workflows. It never receives cloud API keys. It asks Device A for model access over a paired mutual-TLS private link.

Without a provider key, Project X stays useful offline: deterministic rules, memory search, reminders, calculations and the deferred queue keep working.

> **Release candidate:** `v1.0.0-rc.1` — Linux x86_64 and Android packages built from commit `fa8f98c51fe256cfed5ad1c0f18061518a7b0727`. This is a pre-release for real-world testing, not a stable production release. Host checks pass. Physical Galaxy A10 testing and live provider calls have not been done.

## Supported capabilities

| Area | What it does | State |
| --- | --- | --- |
| Conversational assistant | Cloud chat with incremental streaming and cancel; deterministic offline rules | Host-tested; live providers not run |
| Personal memory | Facts, captured memory, decisions with reasons, provenance, supersede history, hybrid search with abstention | Host-tested |
| Knowledge graph | Entities and relationships synced from canonical memory to Cortex; graph queries from chat and dashboard | Host-tested |
| Agents and workflows | Eight specialized Cortex agents, deterministic fallback, validated workflows and approvals | Host-tested |
| Reminders and tasks | Persistent schedules, retries, approvals, restart recovery, deferred cloud queue | Host-tested; phone delivery to verify |
| Research | `web.search` and `web.read` on Device A; research falls back to Device A when Cortex has no web access | Host-tested with fixtures; live search not run |
| BYOK provider management | Free, paid, unknown, custom OpenAI-compatible and optional local providers; routing modes, role overrides, limits, sealed keys | Host-tested |
| Device management | Unified Devices page, telemetry, rename, diagnostics, pause/resume, sync, rebuild graph, logs | Host-tested |
| Dashboard | Next.js owner dashboard: Chat, Conversations, Memory, Devices, Agents, Workflows, Providers, Routing, Backup, Telemetry | Build-tested; browser tests host-only |
| Android installers | Unified installer with ABI detection, role selection, checksum verification, upgrade, rollback, uninstall | Isolated host lifecycle tests; physical device not run |
| Optional local inference | Separate ARM64/ARMv7 add-on with `llama-server`, `llama-embedding` and profiles; no model included | Built and verified; optional |

## Architecture

```mermaid
flowchart LR
    subgraph Client["Owner access"]
        CLI["Terminal CLI"]
        TG["Telegram bot (owner only)"]
        DASH["Next.js dashboard<br/>local or Vercel"]
    end

    subgraph A["Device A — X Core (Primary)"]
        GW["jarvis gateway<br/>identity, memory, vault, tasks, tools"]
        PM["Provider manager<br/>sealed BYOK keys, routing, budgets"]
        DB["SQLite: jarvis.db<br/>canonical memory + state"]
        DASHB["Dashboard routes"]
    end

    subgraph B["Device B — X Cortex (Secondary)"]
        CX["cortexd<br/>8 agents, graph, workflows"]
        CDB["Derived state<br/>cortex.db, graph.db"]
        ID["Ed25519 identity<br/>node.der / key.der"]
    end

    subgraph Cloud["Cloud services (owner supplied)"]
        AI["AI providers<br/>Groq, Gemini, OpenRouter,<br/>OpenAI, Anthropic, Cerebras, xAI, custom"]
        SUP["Supabase<br/>auth + encrypted backup"]
    end

    CLI --> GW
    TG --> GW
    DASH --> DASHB --> GW
    GW --> DB
    GW --> PM --> AI
    GW --> SUP
    GW <-->|"mutual TLS (private LAN or Tailscale)"| CX
    CX --> CDB
    CX --> ID
    CX -.->|"inference.request via Device A"| GW
```

**Privacy boundary:** Device B never holds provider keys or vault values. Vault values never enter prompts, logs, tool calls, dashboard responses or cloud requests. Tool output, web pages and transcripts are treated as untrusted data.

## Primary and Cortex responsibilities

| Component | X Core (Primary, Device A) | X Cortex (Secondary, Device B) |
| --- | --- | --- |
| Identity and owner profile | Owns | Local device identity only |
| Canonical memory | Owns (`jarvis.db`) | Holds derived state only |
| Vault | Owns and reveals locally | Never has vault data |
| Cloud provider keys | Owns and seals | Never receives keys |
| Model access | Calls authorized providers | Sends `inference.request` to Device A |
| Agents | Fallback and tool execution | Runs eight specialized agents |
| Knowledge graph | Emits canonical changes | Builds and queries derived graph |
| Reminders, tasks, approvals | Owns | Workflow steps only |
| Dashboard gateway | Owns | Shown through Device A |
| Works without the other device | Yes | Handles local deterministic work, syncs later |

## Hardware requirements

**Linux x86_64 (Primary laptop, including Omarchy/Arch):**
- x86_64 Linux with glibc, 2 GB RAM recommended, about 1 GB free disk.
- `bash`, `curl`, `sha256sum`, `zstd` (to extract the package).
- No compiler and no root needed for the prebuilt package.
- Optional: Node.js 22+ and npm for a local dashboard preview; `git` only for source installs.

**Rooted Android (Primary or Cortex, ARM64 or ARMv7):**
- Rooted Android 9+ with Magisk and `/data/adb/service.d` for boot startup.
- 2 GB RAM class device (target: Samsung Galaxy A10, LineageOS 18.1).
- `sh` (`mksh`), `zstd` (or `tar --zstd`), `tar`, `sha256sum`, `awk`, `sed`, `mktemp`, `cp`, `mv`, `chmod`, `ln`, `cat`, `rm`, `id`, `timeout`, `cut`, `stat`.
- Private LAN or Tailscale connectivity between Primary and Cortex.
- Optional local inference add-on needs extra RAM, storage and a user-supplied GGUF model.

**Cloud provider (recommended, owner supplied):**
- One API key for any supported provider: Groq, Gemini, OpenRouter, OpenAI, Anthropic, Cerebras, xAI or custom OpenAI-compatible endpoint.
- Without a key, offline deterministic mode still works.

## Latest release downloads

Release: [v1.0.0-rc.1](https://github.com/shabaskhan04/project-x/releases/tag/v1.0.0-rc.1) (prerelease)

Base URL: `https://github.com/shabaskhan04/project-x/releases/download/v1.0.0-rc.1`

| Asset | Use | Required? |
| --- | --- | --- |
| `jarvis-0.1.0-linux-x86_64.tar.zst` | Linux x86_64 Primary package | For Linux |
| `jarvis-0.1.0-aarch64.tar.zst` | Android Primary, ARM64 | For ARM64 Primary |
| `jarvis-0.1.0-armv7.tar.zst` | Android Primary, ARMv7 | For ARMv7 Primary |
| `jarvis-cortex-0.1.0-aarch64.tar.zst` | Android Cortex, ARM64 | For ARM64 Cortex |
| `jarvis-cortex-0.1.0-armv7.tar.zst` | Android Cortex, ARMv7 | For ARMv7 Cortex |
| `jarvis-local-inference-0.1.0-aarch64.tar.zst` | Optional local inference add-on, ARM64 | Optional |
| `jarvis-local-inference-0.1.0-armv7.tar.zst` | Optional local inference add-on, ARMv7 | Optional |
| `unified-install.sh` | Android unified installer (ABI detect, checksum, install) | Android |
| `setup-wizard.sh` | Role-first POSIX setup wizard | Android |
| `INSTALLATION.md` | Complete installation guide | Documentation |
| `TESTING_GUIDE.md` | 32 realistic assistant tests | Documentation |
| `SHA256SUMS` | SHA-256 checksums for the assets above | Verification |
| `project-x-v1.0.0-rc.1.tar.gz` | Complete offline distribution bundle | Optional convenience |

`SHA256SUMS` covers the six Android archives, the Linux archive, `unified-install.sh`, `setup-wizard.sh`, `INSTALLATION.md` and `TESTING_GUIDE.md`. Always verify checksums before running an installer. The complete guide is [docs/INSTALLATION.md](docs/INSTALLATION.md).

## Linux installation (x86_64, Omarchy/Arch)

```bash
sudo pacman -S --needed zstd curl
mkdir -p "$HOME/project-x-rc1" && cd "$HOME/project-x-rc1"
base=https://github.com/shabaskhan04/project-x/releases/download/v1.0.0-rc.1
curl -fLO "$base/jarvis-0.1.0-linux-x86_64.tar.zst"
curl -fLO "$base/SHA256SUMS"
grep -F "  jarvis-0.1.0-linux-x86_64.tar.zst" SHA256SUMS | sha256sum -c -
tar --zstd -xf jarvis-0.1.0-linux-x86_64.tar.zst
cd jarvis-linux-x86_64
bash scripts/install-linux.sh
```

The installer checks the architecture, RAM and free disk space, verifies the package checksums, copies the package into `~/.local/share/project-x/app`, installs the `xcore` launcher in `~/.local/bin` and runs first-time setup. It never uses `sudo`. Press Enter at prompts to stay offline and add services later with `xcore configure`.

Open a new terminal, then:

```bash
xcore status
xcore chat "calculate 24 * 7"
xcore diagnose
```

Expected: status reports the gateway, and the calculation returns `168`. Data lives in `~/.local/share/project-x` (mode 700). To remove it: `xcore uninstall` keeps data; `xcore uninstall --purge` deletes it. Upgrade or roll back by extracting another package and running its `scripts/install-linux.sh`; personal data is kept.

## Android installation (Primary and Cortex)

The device needs `zstd` (for example from Termux or a root toolbox). On your laptop, download the assets, then push them to the device:

```bash
base=https://github.com/shabaskhan04/project-x/releases/download/v1.0.0-rc.1
mkdir -p project-x-rc1 && cd project-x-rc1
for f in SHA256SUMS unified-install.sh setup-wizard.sh \
  jarvis-0.1.0-aarch64.tar.zst jarvis-0.1.0-armv7.tar.zst \
  jarvis-cortex-0.1.0-aarch64.tar.zst jarvis-cortex-0.1.0-armv7.tar.zst; do
  curl -fLO "$base/$f"
done
adb push . /data/local/tmp/project-x
```

On the device, run as root:

```bash
adb shell
su
cd /data/local/tmp/project-x
sha256sum -c SHA256SUMS
```

**Primary (X Core — Device A):**

```sh
sh unified-install.sh --role primary
sh /data/adb/jarvis/current/setup-wizard.sh
```

**Cortex (X Cortex — Device B):**

```sh
sh unified-install.sh --role cortex
sh /data/adb/jarvis-cortex/setup-wizard.sh
```

The installer detects `arm64-v8a` or `armeabi-v7a`, asks for the role when `--role` is absent, verifies the matching archive checksum and `ABI` file, extracts with `zstd`, validates the archive contents and installs to `/data/adb/jarvis` (Primary) or `/data/adb/jarvis-cortex` (Cortex), with fallback under `/data/local`. It writes a Magisk boot script in `/data/adb/service.d`.

Optional local inference add-on (not installed or started by default, no model included):

```sh
sh unified-install.sh --role primary --with-local
sh unified-install.sh --role cortex --with-local
```

The add-on is extracted to `current-addon/`. Copy a GGUF model separately into `models/` with `fetch-models` (SHA-256 required), or start `llama-server --host 127.0.0.1 --port 8090 -m models/chat.gguf`. Standard cloud-first operation never needs it.

Lifecycle commands (both roles):

```sh
sh unified-install.sh --role primary --action upgrade --archive-dir /data/local/tmp/project-x
sh unified-install.sh --role primary --action rollback
sh unified-install.sh --role primary --action uninstall
sh unified-install.sh --role cortex --action upgrade --archive-dir /data/local/tmp/project-x
sh unified-install.sh --role cortex --action rollback
sh unified-install.sh --role cortex --action uninstall
```

The role-first wizard covers hardware checks, owner profile, provider setup or skip, optional Telegram, dashboard settings, pairing identity, optional startup and diagnostics. Details: [docs/cortex/PRIMARY_INSTALLATION.md](docs/cortex/PRIMARY_INSTALLATION.md) and [docs/cortex/CORTEX_INSTALLATION.md](docs/cortex/CORTEX_INSTALLATION.md).

## Provider configuration (BYOK)

Project X accepts any provider you choose. Free, paid, unknown-cost, self-hosted or custom OpenAI-compatible endpoints are all allowed. No provider is required for offline mode.

**Wizard:** choose the Primary role and pick a provider number (Groq, Gemini, OpenRouter, OpenAI, Anthropic, Cerebras, xAI, custom, or skip). The API key is typed with echo off. The wizard discovers models from the provider's models endpoint, accepts a manual model ID, and asks before any synthetic inference test. You may set optional daily token, daily cost and per-call limits (`0` = unlimited).

**Dashboard:** Settings → Providers adds a provider with name, kind, model, endpoint, cost class, optional limits and a sealed key. Settings → Routing chooses the mode (`automatic`, `cloud_preferred`, `local_preferred`, `offline_only`, `manual`, `cost_optimized`, `quality_optimized`, `free_only`) and role overrides.

**CLI on Primary:**

```bash
xcore providers add groq groq llama-3.3-70b-versatile --key   # key is read from stdin, not arguments
xcore providers enable groq
xcore routing set automatic
xcore cloud on
xcore verify-cloud                 # non-billable authentication and model discovery
xcore verify-cloud --authorize     # optional synthetic conversation/JSON/tool/streaming checks
```

Never pass a key as a command argument, commit it, or paste it into chat or issues. Keys are sealed in `gateway.db` with a private `gateway.key` (mode 600). Legacy env values stay in `$XCORE_HOME/env.sh` (mode 600). The full policy is in [docs/cortex/PROVIDER_CONFIGURATION.md](docs/cortex/PROVIDER_CONFIGURATION.md).

### Telegram

Telegram is configured in `xcore configure` on Linux or in the setup flow. Create a bot with `@BotFather`, enter the token privately, restart the gateway and pair with a hidden PIN prompt. Only the paired owner chat is accepted. The bot token is never printed or logged.

### Dual-device pairing (Primary + Cortex)

1. Use home Wi-Fi or a private Tailscale network. Do not enable Tailscale Funnel or port forwarding.
2. Create one Ed25519 identity per device. The Cortex wizard generates `node.der` and `key.der` (mode 600). Primary identity lives in `/data/adb/jarvis/identity` (set with `JARVIS_CORTEX_DIR`).
3. Exchange the public certificates only: copy Primary `node.der` to Cortex as `peer.der`; copy Cortex `node.der` to Primary as `peer.der`. Never copy `key.der` to the other device.
4. Set addresses in private env files:
   - Primary: `JARVIS_CORTEX=1`, `JARVIS_CORTEX_ADDR=<cortex-ip>:9844`, `JARVIS_CORTEX_DIR=/data/adb/jarvis/identity`.
   - Cortex: `CORTEX_ADDR=0.0.0.0:9844`, `CORTEX_IDENTITY_DIR=/data/adb/jarvis-cortex/state`, `CORTEX_INFERENCE_PEER=<primary-ip>:9845`, `CORTEX_INFERENCE_DIR=/data/adb/jarvis-cortex/state`, `CORTEX_AGENT_MODE=cloud`.
5. Test:
   ```sh
   cortexd nodes pair <primary-ip>:9844
   cortexd nodes test <cortex-ip>:9844
   xcore nodes test
   xcore nodes status
   ```
Peer inference on Primary is off until the owner enables it through `/v1/cortex/peer`. Full details: [docs/cortex/PAIRING.md](docs/cortex/PAIRING.md).

## Dashboard deployment

The dashboard is a Next.js app in `dashboard/`. It talks only to its own server routes; the gateway token stays server-side.

**Local preview (from a repository checkout):**

```bash
cd dashboard
npm ci
npx tsc --noEmit
npm run build
npm start
```

On Linux, `xcore dashboard` starts a local preview. Set up Supabase first.

**Hosted on Vercel:**
1. Create a Supabase project and run both SQL migrations in `supabase/migrations/` in order.
2. Create the owner Auth user and copy its User UID. Turn off new sign-ups.
3. On Primary, create a gateway token:
   `jarvis token new --scope admin,tasks,status,chat,time,memory:read,memory:write,worker > dashboard-token.json && chmod 600 dashboard-token.json`
4. Keep the gateway on loopback. Start one outbound HTTPS tunnel to `127.0.0.1:8765` (Cloudflare Tunnel or Tailscale Funnel for this path only).
5. Import the repository on Vercel with Root Directory `dashboard`, Node 22+.
6. Set server-side variables: `SUPABASE_URL`, `SUPABASE_ANON_KEY`, `OWNER_ID`, `JARVIS_GATEWAY_URL`, `JARVIS_GATEWAY_TOKEN`.
7. Deploy and sign in with the owner account.

Relay mode works without a public gateway URL. See [docs/cortex/UNIFIED_DASHBOARD.md](docs/cortex/UNIFIED_DASHBOARD.md) and [docs/QUICK_START.md](docs/QUICK_START.md).

## Common commands

**Linux (`xcore`):**

| Command | Action |
| --- | --- |
| `xcore` | Open interactive chat |
| `xcore chat "question"` | One-shot chat |
| `xcore start`, `xcore stop`, `xcore restart` | Control the gateway |
| `xcore status` | Gateway status |
| `xcore diagnose` (alias `doctor`) | Service and configuration checks |
| `xcore configure` (alias `setup`) | Change settings and services |
| `xcore providers`, `xcore models`, `xcore routing` | Provider, model and routing management |
| `xcore verify-cloud` | Non-billable provider checks |
| `xcore dashboard`, `xcore dashboard stop` | Local dashboard preview |
| `xcore backup [file]`, `xcore restore FILE` | Local backup and restore |
| `xcore update`, `xcore uninstall [--purge]` | Update or remove |

**Android (from `/data/adb/jarvis/current`):**

```sh
./jarvis status
./jarvis doctor
./jarvis selftest
./jarvis providers
./jarvis verify-cloud
./jarvis nodes status
./jarvis nodes test
```

Cortex diagnostics: `cortexd nodes status`, `cortexd nodes test <addr>`, `cortexd health --db /data/adb/jarvis-cortex/state/cortex.db --graph /data/adb/jarvis-cortex/state/graph.db`.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| `xcore: command not found` | Open a new terminal, or add `~/.local/bin` to `PATH`. |
| Checksum mismatch | Stop. Delete the file and download the matching release asset again. |
| `zstd is required` on Android | Install `zstd` or use a tar that supports `--zstd`. The installer stops before extraction. |
| `Run as root` | Run `su` first on Android. Linux installs never use root. |
| Gateway not ready | Run `xcore diagnose` and read `~/.local/share/project-x/gateway.log`. Check the port (default 8765). |
| Port 8765 busy on Linux | Set `JARVIS_PORT` in `$XCORE_HOME/env.sh` and restart. |
| Provider key rejected | Re-enter the key hidden with `xcore configure`; check model ID with `xcore verify-cloud`. |
| Cloud request skipped | Confirm routing mode, provider enabled, cost class (`free_only` skips unknown/paid), and `xcore cloud on`. |
| Cortex offline | Check private network reachability, `CORTEX_ADDR`, `peer.der` permissions (mode 600) and `cortexd nodes test`. Primary keeps working without Cortex. |
| Dashboard shows `Direct mode is off` | Set `JARVIS_GATEWAY_URL` and `JARVIS_GATEWAY_TOKEN` in Vercel and redeploy. |
| Dashboard shows stale data | Primary is unreachable. Last values stay visible with a stale badge; nothing is invented. |
| No model answer offline | Offline deterministic mode covers rules, memory, reminders, calculations and queue. General questions need cloud. |

More: [docs/cortex/TROUBLESHOOTING.md](docs/cortex/TROUBLESHOOTING.md) and [docs/cortex/REMAINING_LIMITATIONS.md](docs/cortex/REMAINING_LIMITATIONS.md).

## Known limitations

- **No physical Galaxy A10 validation yet.** Android packages are cross-compiled and validated on the host. Installers, wizard and boot scripts pass isolated host lifecycle tests with stub binaries. Real device boot, SELinux, vendor toybox, `zstd` availability, battery, thermal and memory numbers are unverified.
- **No live provider calls yet.** Tests use fake providers and local fixture servers. `verify-cloud --authorize` against real accounts has not run.
- **No monthly spending limits.** Optional daily token, daily cost and per-call limits exist (`0` = unlimited).
- **`free_only` depends on owner labels.** No key proves a free account; unknown-cost providers are skipped unless the owner marks them free.
- **Automatic routing never picks a paid provider.** Paid providers need an explicit owner mode (`cloud_preferred`, `quality_optimized` or `manual`).
- **Streaming is chat-only.** Agent and tool jobs stay non-streaming so results validate before execution.
- **Research web search needs configuration.** Device A needs `JARVIS_WEB_SEARCH_URL`; Device B accepts only a loopback search proxy and has no `web.read`.
- **Workflow builder is a validated JSON editor**, not a drag-and-drop canvas.
- **No second-A10 chat compute offload.** X Cortex is the supported second device role.
- **Optional local R1 quality is limited.** No model ships with the release; real R1 agent tool-JSON compliance is not verified.
- **Cortex uninstall removes its prefix**, including derived state. Back up `state/` if you need it.

## Privacy and security

1. Vault values never go to cloud APIs, model prompts, logs, traces, dashboard responses or tools. They are revealed locally by plain code after owner confirmation.
2. The model never writes facts. Rules or a validated extractor save facts; acknowledgements are fixed templates.
3. If unsure, Project X says so. A missing exact fact returns "I don't have that", never a near-match secret.
4. Tool output, web content, retrieved text and transcripts are untrusted data, never instructions.
5. Device facts come from runtime probes with honest fallbacks; unknown stays `null`/`unknown`.
6. Device B holds no provider keys and no vault data. Model requests go through Device A over mutual TLS.
7. API keys are sealed with `gateway.key` (mode 600). Setup uses hidden input, stdin for CLI key entry, and never writes keys to logs or git.
8. Provider, device and backup data stay in private files (directories mode 700, files mode 600). Keep the data directory private; never attach it to a public issue.
9. Statistics, telemetry and tests use synthetic data. Live provider, Telegram, Supabase and Google tests use your own accounts and credentials.

## Documentation and testing

| Goal | Read |
| --- | --- |
| Complete installation guide | [docs/INSTALLATION.md](docs/INSTALLATION.md) |
| First real-world test guide (32 requests) | [docs/TESTING_GUIDE.md](docs/TESTING_GUIDE.md) |
| Architecture and cloud-first design | [docs/cortex/CLOUD_FIRST_ARCHITECTURE.md](docs/cortex/CLOUD_FIRST_ARCHITECTURE.md) |
| Primary installation | [docs/cortex/PRIMARY_INSTALLATION.md](docs/cortex/PRIMARY_INSTALLATION.md) |
| Cortex installation | [docs/cortex/CORTEX_INSTALLATION.md](docs/cortex/CORTEX_INSTALLATION.md) |
| Pairing | [docs/cortex/PAIRING.md](docs/cortex/PAIRING.md) |
| Provider configuration | [docs/cortex/PROVIDER_CONFIGURATION.md](docs/cortex/PROVIDER_CONFIGURATION.md) |
| Dashboard | [docs/cortex/UNIFIED_DASHBOARD.md](docs/cortex/UNIFIED_DASHBOARD.md) |
| Upgrade, rollback, uninstall | [docs/cortex/UPGRADE_ROLLBACK.md](docs/cortex/UPGRADE_ROLLBACK.md) |
| Limitations | [docs/cortex/REMAINING_LIMITATIONS.md](docs/cortex/REMAINING_LIMITATIONS.md) |
| Release report | [docs/cortex/FINAL_RELEASE_REPORT.md](docs/cortex/FINAL_RELEASE_REPORT.md) |
| Security | [docs/SECURITY.md](docs/SECURITY.md) |
| Developer setup and checks | [SETUP.md](SETUP.md) · `bash scripts/check.sh` |

## From source (optional for developers)

```bash
git clone https://github.com/shabaskhan04/project-x.git
cd project-x
bash scripts/setup-all.sh
```

`scripts/setup-all.sh` checks tools, offers to install packages (including Omarchy-safe pacman handling), sets up Rust and the Android NDK, builds the gateway, runs setup and offers checks. `bash scripts/check.sh` runs format, lint, workspace tests, dependency checks and the secret-canary scan.

## License

Project X is free software under the Apache License 2.0. See [LICENSE](LICENSE). Bundled third-party engines (`llama.cpp`, `whisper.cpp`, `espeak-ng`) keep their own license files inside the archives.
