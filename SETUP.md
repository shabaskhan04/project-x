# Project-X setup guide

**Installing the published R1 server?** Follow the [standalone setup guide](docs/STANDALONE.md) for Linux or Android Termux. It includes verified downloads, model registration, startup and troubleshooting. Use `xcore-r1` for that installation.

The sections below cover the source and rooted-device installations.

**Architecture:** cloud-first assistant with an offline-capable deterministic
core. Device A (X Core) owns provider credentials, routing, identity, memory,
Telegram, voice and device control. Device B (X Cortex) runs the eight agents
and graph and sends model requests through Device A over mTLS; it never holds
provider keys. **No local conversational model is required, downloaded or
started by default.** R1/llama.cpp is an optional add-on with explicit config.

**Required services in the full setup:** cloud provider, dashboard, Telegram,
MCP tools and morning brief, Google accounts and OAuth, Supabase backup and
sync, encrypted relay, LAN HTTP access and laptop tools. The full setup also
requires a second A10 compute node. Its pairing is host-tested only and is not
wired into chat yet. **Optional:** embeddings, voice (Whisper), the R1 local
add-on and the Linux coding worker. Press Enter at a setup prompt to stay
offline and add a service later with `xcore setup`. Without a provider, rules,
memory, reminders, search and the deferred queue still work.

- **Part A: Linux** — a laptop or desktop. This is the development machine and
  the optional heavy worker.
- **Part B: A10** — the rooted Samsung Galaxy A10. This is the primary
  computer that owns the database, reminders, tasks and vault.

Read the [security notes](docs/SECURITY.md) first. Project-X is a host-tested
release candidate. No test has run on a real A10 yet. Use synthetic data until
you finish the real-phone checks in
[docs/device-checklist.md](docs/device-checklist.md).

Product name is **Project-X**. The assistant is **X**. The repository, crate
names and CLI commands stay `jarvis` for compatibility.

---

## Part A: Linux

### A0. One-command start

For complete one-command laptop setup from a source checkout, run:

```bash
bash scripts/setup-all.sh
```

It checks and offers to install the laptop tools, Rust targets and cargo tools,
checks or downloads the Android NDK, builds the gateway, runs the interactive X
setup and optionally runs the automated checks. It asks before using sudo or
downloading the NDK.

If the tools and NDK are already ready and you only want to configure and use X
on Linux, run this from the repository root:

```bash
bash xcore.sh
```

The setup asks for the required services one by one and turns them on where
the script can. Input is hidden where a value is private. Press Enter to stay
offline and add a part later, or type `off` to clear a saved value. Setup
writes the values to the private `env.sh` (mode 600).

- **Cloud:** provider kind (`XCORE_CLOUD_KIND`; default `groq`, also `gemini`, `openrouter`, `cerebras`, `openai`, `custom`) and API key. Setup verifies the key against the provider model endpoint, sets policy `always` and runs `jarvis cloud on`. If the switch does not turn on, setup reports cloud as missing. Providers added later default to cost `unknown`; mark `cost: free` only after verifying entitlement. Device B never stores this key.
- **Telegram:** bot token. After the gateway starts, setup calls the Telegram
  `getMe` endpoint. It reports Telegram as set up only when Telegram accepts
  the token. Pair after setup with `xcore pair`.
- **Dashboard:** Supabase URL, anon key and owner UUID. Setup writes
  `dashboard/.env.local`, creates the dashboard token, and builds and starts a
  local preview by default. After writing the settings, setup checks Supabase
  `auth/v1/settings` and calls the local gateway `/v1/status` with the
  dashboard token. It reports the dashboard as set up only when both checks
  pass. Vercel variables and the two SQL files are printed for the hosted
  deployment.
- **Supabase backup and sync and encrypted relay:** user access token, device
  UUID, recovery passphrase and mail key. Setup generates missing values and
  saves them in `env.sh`. After start, setup calls Supabase
  `rest/v1/rpc/backup_owner` with the access token. It reports backup and sync
  as set up only when Supabase returns the owner UUID. It reports the encrypted
  relay as set up only when the mail key is saved and this Supabase check
  passes.
- **Embeddings (optional):** path to a local embedding GGUF or loopback URL,
  or skip with Enter to use keyword-only search. Cloud embeddings are configured
  separately in the provider manager. Setup never requires an embedding model.
- **Voice (optional):** Whisper model path, tool check (`whisper-cli`, `ffmpeg`,
  `espeak-ng`) and optional button input settings. Setup sets voice reply on
  when a model is provided. Missing voice is reported as optional, not a
  blocker for text operation.
- **MCP tools:** path to `mcp.json`. Setup copies it into the private data
  directory and checks that at least one enabled server has an approved tool
  and a usable transport (an `https://` URL with an `https://` probe, or an
  absolute executable command). After the gateway starts, setup runs
  `jarvis mcp list` for each usable server. It reports MCP tools as on only if
  every usable server answers with a tool list and no error.
- **Google accounts:** OAuth client ID and optional secret. Connect the Google
  account after setup with `xcore google authorize` (see
  [docs/providers.md](docs/providers.md)). After the gateway starts, setup runs
  `jarvis google accounts`. It reports accounts as connected only if at least
  one account is active (not revoked) and has refresh access. Otherwise setup
  reports Google OAuth as missing.
- **LAN HTTP:** private IPv4 address. Use only on an encrypted network; HTTP is
  cleartext. After start, setup checks that the address is on a local network
  interface and that the gateway answers on `http://ADDR:PORT/v1/status`. It
  reports LAN HTTP as set up only when both checks pass.
- **Morning brief:** setup resumes it after the gateway starts.
- **Laptop tools:** setup checks `python3`, `git` and `npm`.
- **Second A10 compute node:** required, but the current build has pairing only
  and is not wired into chat yet. After the gateway starts, setup runs
  `jarvis nodes`. It reports the node as paired only when at least one node is
  listed, and still notes that chat work is not routed to it. Otherwise setup
  lists it as missing.

At the end, setup lists any required services still missing and lets you
continue in offline mode. Rules, memory, reminders and the queue keep working
offline. A local chat model is optional and not needed. The Linux coding worker
is optional and can be set up later.

In chat, `/status`, `/tasks`, `/reminders`, `/nodes`, `/jobs` and `/doctor`
print plain text, not raw JSON. The same `/status`, `/help`, `/tasks`,
`/reminders`, `/nodes`, `/jobs`, `/remind` and `/schedule` commands also work in
dashboard chat.

- **Cloud:** provider kind (default `groq`; `gemini`, `openrouter`, `cerebras`,
  `openai` or `custom` via `XCORE_CLOUD_KIND`, with optional
  `XCORE_CLOUD_MODEL`/`XCORE_CLOUD_URL`) and API key. With a key, setup writes
  the matching profile endpoint and `JARVIS_CLOUD_POLICY=always`, probes the
  provider's model endpoint, and runs `jarvis cloud on`. Automatic routing is
  cloud-first and never silently uses paid models; mark a provider `free` only
  after verifying entitlement. X keeps local rules and the queue working
  offline.
- **Telegram:** bot token from `@BotFather`. Setup saves `JARVIS_BOT_TOKEN` in
  `env.sh`. Pair your phone after setup with `xcore pair`.
- **Dashboard:** Supabase project URL, the public anon key and the owner Auth
  user UUID. Setup checks the project, creates a gateway token with the
  dashboard scopes, writes `dashboard/.env.local` (mode 600) and saves the
  token in `$XCORE_HOME/dashboard-token.json` (mode 600). It also asks for an
  public HTTPS gateway URL for a Vercel-hosted dashboard in direct mode (required; the encrypted relay is also required). Run both
  SQL migration files in the Supabase SQL editor once, and create the owner
  user in Supabase Authentication. Host the dashboard on Vercel; the phone
  serves only the gateway API. See
  [docs/VERCEL_DASHBOARD.md](docs/VERCEL_DASHBOARD.md). Setup can also start a
  local preview at `http://127.0.0.1:3000`.

If Rust is missing, setup offers to run the Linux setup script. Then it builds
the gateway, writes private settings to `~/.local/share/project-x/env.sh`
(mode 600), starts the gateway in the background and installs `xcore` in
`~/.local/bin`. Keys stay out of the repository and shell history. Without a
key, cloud stays off. Setup keeps lines you added to `env.sh`, such as
`JARVIS_WORKER_REPOS`.

Open a new terminal, then run:

```bash
xcore                 # chat in the terminal
xcore status          # gateway state
xcore stop            # stop the background gateway
xcore restart         # reload settings after editing env.sh
xcore setup           # change cloud, Telegram or dashboard settings
xcore dashboard       # build if needed and start a local dashboard preview
xcore dashboard stop  # stop the local preview
```

Settings and databases live in `~/.local/share/project-x/`. To use another
directory, set `XCORE_HOME` before running the script. The remaining steps in
Part A explain the manual path and optional features.

### A1. Install the tools

On Debian, Ubuntu or WSL2 Ubuntu:

```bash
bash scripts/setup-linux.sh
```

On Arch, Omarchy, EndeavourOS or Manjaro:

```bash
bash scripts/setup-arch.sh
```

The script installs the system tools (compiler, CMake, Git, curl, zstd, jq,
Python 3, sqlite3, shellcheck, QEMU user mode), Rust stable with the `clippy`
and `rustfmt` components, the two Android Rust targets, and `cargo-ndk`,
`cargo-deny` and `cargo-audit`. It warns if Node 20+ or Docker is missing; it
does not install those for you. On Omarchy it installs missing packages only
and skips the direct `pacman -Syu` upgrade, which Omarchy blocks.

Only needed for the A10 packages, run this once too:

```bash
bash scripts/setup-ndk.sh
```

The NDK goes to `~/android-ndk/android-ndk-r26d`. If you keep it elsewhere, set
`ANDROID_NDK_HOME` when you build.

Open a new shell, or load Rust in the current one if `cargo` is not already on
`PATH`:

```bash
command -v cargo >/dev/null || . "$HOME/.cargo/env"
```

`setup-ndk.sh` saves `ANDROID_NDK_HOME` and `ANDROID_NDK_ROOT` in `~/.bashrc`.
Open a new shell, or run the export lines it prints, before building packages.

For the voice tests, install `ffmpeg` with `libopus`. Without it, the opus test
skips and says why.

### A2. Build the gateway

From the repository root:

```bash
cargo build --locked -p jarvis-gateway --bin jarvis
```

The binary is `target/debug/jarvis`.

### A3. Start the gateway in a private directory

The working directory must belong to you and have no group or other access.
Run the gateway in one terminal:

```bash
bin="$PWD/target/debug/jarvis"
work=$(mktemp -d)
chmod 700 "$work"
printf 'Working directory is %s\n' "$work"
(cd "$work" && "$bin" serve")
```

In a second terminal, go to the printed directory. Every CLI command must run
from that same directory because it uses the private socket `jarvis.sock`:

```bash
bin="/absolute/path/to/repo/target/debug/jarvis"
cd /path/printed/above
"$bin" status
"$bin" doctor
"$bin" selftest
```

`status` should show `ready`. `Ctrl+C` stops the server. The directory keeps
`jarvis.db`, `gateway.db` and `daemon.lock`. Keep the whole directory private.

### A4. Try the local features

Run these from the same private directory:

```bash
"$bin" chat "calculate 24 * 7"
"$bin" memory add "Dentist is on Friday at 10:00"
"$bin" memory search dentist
"$bin" reminders add "in 2 minutes" "Check the oven"
"$bin" reminders list
"$bin" tasks
```

If the gateway is not running, the CLI answers with a connection error. Start
it again in the first terminal and retry.

### A5. HTTP API and tokens (required in the full setup)

The gateway also listens on `127.0.0.1:8765` by default. Set `JARVIS_PORT` to
change it. Create a least-privilege token on the local socket:

```bash
"$bin" token new --scope chat,status,memory:read
```

Save the token privately. Send it as `Authorization: Bearer <token>`. The
server stores only a hash. Do not put the token in history, logs or the
repository. LAN access is off. Set `JARVIS_LAN` to a private IPv4 address only
if an encrypted network protects the cleartext HTTP traffic.

The API contract is in [docs/openapi.json](docs/openapi.json). Regenerate it
with:

```bash
cargo run --quiet --locked -p jarvis-gateway --bin jarvis -- openapi > docs/openapi.json
```

### A6. MCP tools and the morning brief (required)

Put an owner-controlled `mcp.json` in the working directory. Every server is
disabled until you set `"enabled": true`. Remote servers also need a separate
HTTPS `probe` URL. See [docs/stage-09.md](docs/stage-09.md) for examples,
including a read-only GitHub entry.

```bash
"$bin" mcp list calendar
"$bin" mcp call calendar lookup '{}'
"$bin" mcp list github
```

Read tools run directly. Write, destructive and spend tools need the exact call
with `--confirm`, or `"preapproved": true` on that one tool. Treat all tool
output as untrusted data.

The morning brief is required in the full setup. The current code starts it
paused, so resume it during setup:

```bash
"$bin" brief
"$bin" brief resume
"$bin" brief run
"$bin" brief pause
```

### A7. Cloud providers (recommended; cloud-first architecture)

An authorized cloud provider supplies the assistant's cloud-first intelligence.
Without one, offline rules, memory, reminders, keyword search and the deferred
queue still work (deterministic mode). A fresh database starts with cloud off
and policy `never`. Supported kinds: `groq`, `gemini`/`google`, `openrouter`,
`cerebras`, `openai`, `anthropic`, `xai`, `custom` and `local`; set
`XCORE_CLOUD_KIND` during `xcore setup` or add providers with
`jarvis providers add`. All cloud providers default to cost `unknown`;
`automatic` routing is cloud-first (free, then unknown, never explicitly paid)
and `free_only` routes only to providers explicitly marked free. No provider is
assumed free without verified configuration. Device B never stores these keys.
See [docs/providers.md](docs/providers.md).

```bash
export JARVIS_CLOUD_PROFILE=groq     # google for Gemini
export JARVIS_CLOUD_KEY=...        # keep private, not in history
export JARVIS_CLOUD_MODEL=...
export JARVIS_CLOUD_POLICY=ask
export JARVIS_CLOUD_TOKENS=...
export JARVIS_CLOUD_MICROS=...
export JARVIS_CLOUD_CALL_MICROS=...
```

Start the gateway with those variables set, then use the local CLI:

```bash
"$bin" cloud on
"$bin" cloud approve 42
"$bin" cloud off
```

Read [docs/stage-08.md](docs/stage-08.md) for probes, limits and masking.
An API key does not prove that use is free. Confirm a free entitlement with no
metered overage before you enable it. No profile upgrades automatically or
falls back to a paid model. A provider marked free at `unknown` is skipped in
`free_only` mode; verify entitlement first. The gateway uses bounded
non-streaming requests (redaction, budgets and JSON validation finish before
delivery); provider SSE capability is reported but not consumed. Live cloud
calling requires owner credentials and was not exercised in this pass.

### A8. Telegram (required)

Set `JARVIS_BOT_TOKEN` privately before `jarvis serve`. In a private chat with
the bot, send `/pair CODE` within five minutes. Only the first owner can pair.
Commands include `/status`, `/help`, `/tasks`, `/approve ID`, `/resume ID`,
`/cancel ID`, `/remind` and `/vault`. Use a dedicated PIN and prefer local
access for sensitive use. Full rules are in
[docs/stage-06.md](docs/stage-06.md).

### A9. Voice (optional; independent of cloud inference)

Install `ffmpeg` with `libopus`, `whisper-cli` from whisper.cpp and
`espeak-ng`. Set `WHISPER_MODEL` to a local tiny model. Set
`JARVIS_VOICE_REPLY=1` to also send audio replies. Details and safety limits
are in [docs/stage-07.md](docs/stage-07.md).

### A10. Linux coding worker (optional; can be set up later)

Needs Python 3.10+ and Git. Write an owner-controlled job file:

```json
{
  "repo": "/absolute/path/to/approved-repo",
  "base": "HEAD",
  "task": "Fix the failing parser test",
  "backend": ["opencode", "run", "{task}"],
  "tests": [["cargo", "test", "--workspace"]],
  "network": false
}
```

Run it:

```bash
python3 tools/worker/worker.py --job job.json --out /private/out
```

The worker uses a disposable checkout, removes remotes and clears credentials.
It writes `patch.diff` and `report.json` and never pushes. Network is denied
through Linux user and network namespaces by default. If the host does not
allow namespaces, the job is refused unless the owner sets `"network": true`.
See [tools/worker/README.md](tools/worker/README.md).

### A11. Backup, restore and dashboard (required)

These need a real Supabase project and owner account. Run `bash xcore.sh setup`
and give the Supabase URL, anon key and owner Auth UUID. Setup writes the
dashboard settings and gateway token for you. You still create the Supabase
project and owner user, and run the two SQL migration files in the Supabase SQL
editor. Host the dashboard on Vercel with the A10 gateway API behind an HTTPS
tunnel; follow [docs/VERCEL_DASHBOARD.md](docs/VERCEL_DASHBOARD.md). For
encrypted backup and restore see [docs/stage-12.md](docs/stage-12.md), and for
the dashboard contract see [docs/stage-13.md](docs/stage-13.md). Never install
the service role key in the dashboard.

### A12. Run the checks

Before you change code, run:

```bash
bash scripts/check.sh
```

It runs format, lint, tests, dependency checks and the secret-canary grep. The
tests need local loopback access. To run the worker tests:

```bash
python3 -m unittest tools/worker/test_worker.py
```

---

## Part B: A10 (Samsung Galaxy A10)

### B0. Before you start

You need:

- A rooted Galaxy A10 with Magisk, LineageOS 18.1 and Android 10. Root shell
  access through `adb shell su -c`. Keep SELinux enforcing.
- A Linux laptop with the tools from Part A, plus `adb`.
- A release package you built, or one whose SHA-256 you trust.
- Synthetic data only, until the phone checks pass.

### B1. Build the Android packages on Linux

From the repository root:

```bash
export ANDROID_NDK_HOME="$HOME/android-ndk/android-ndk-r26d"
./build-release.sh
```

This fetches checksum-pinned sources for llama.cpp, whisper.cpp and espeak-ng,
cross-compiles for `arm64-v8a` and `armeabi-v7a`, and writes two archives under
`dist/`:

- `jarvis-<version>-arm64.tar.zst`
- `jarvis-<version>-armv7.tar.zst`

Each run prints the archive SHA-256. Save it. The full list of build inputs is
in [docs/OPERATIONS.md](docs/OPERATIONS.md).

### B2. Check the phone

On the laptop:

```bash
adb shell getprop ro.product.cpu.abilist
adb shell uname -m
adb shell getprop ro.build.version.sdk
adb shell getprop ro.lineage.version
adb shell getenforce
adb shell su -c id
```

If the ABI list contains `arm64-v8a`, use the `arm64` package. If it only has
`armeabi-v7a`, use the `armv7` package. Record the results and update items A1
to A14 in [docs/assumptions.md](docs/assumptions.md).

Check free RAM and storage:

```bash
adb shell cat /proc/meminfo | head -5
adb shell cat /proc/swaps
adb shell df -h /data
```

### B3. Install the package

Extract on the laptop. Then copy it to a fresh private staging directory on the
phone and run the installer as root. Replace the archive name with the one for
your ABI.

```bash
rm -rf /tmp/jarvis-a10 && mkdir -p /tmp/jarvis-a10
tar -I zstd -xf dist/jarvis-<version>-arm64.tar.zst -C /tmp/jarvis-a10 --no-same-owner

adb shell 'rm -rf /data/local/tmp/jarvis-stage && mkdir -p /data/local/tmp/jarvis-stage'
adb push /tmp/jarvis-a10/. /data/local/tmp/jarvis-stage/
adb shell su -c 'cd /data/local/tmp/jarvis-stage && sh install.sh'
```

What `install.sh` does:

- Checks root, `SHA256SUMS`, and that the package ABI matches the phone.
- Copies the release to `/data/adb/jarvis/release-<id>`, or to
  `/data/local/jarvis/release-<id>` if `/data/adb/jarvis` is not available.
- Sets the data directory to mode 700 and keeps your existing `services.toml`.
- Tests a supervisor heartbeat, runs `selftest` and `doctor`.
- Points `current` at the new release.
- Writes `/data/adb/service.d/jarvis.sh` with mode 700 so Magisk starts the
  gateway on boot. `--termux-battery` adds a Termux battery exemption if you
  need one.

Then reboot the phone:

```bash
adb reboot
```

### B4. Check that it runs

After the reboot, use the data directory that exists on your phone
(`/data/adb/jarvis`, or the fallback `/data/local/jarvis`):

```bash
adb shell su -c 'cd /data/adb/jarvis && ./current/jarvis status'
adb shell su -c 'cd /data/adb/jarvis && ./current/jarvis selftest'
adb shell su -c 'cd /data/adb/jarvis && ./current/jarvis doctor'
```

`status` should show `ready`. `doctor` prints `GREEN`, `AMBER` or `RED` for
each probe. `AMBER` means unverified or degraded; check the line and the hint.
Record real phone output only.

### B5. Add models (all model files are optional)

No model is enabled or needed by default. Cloud-first operation requires no
GGUF. R1/llama.cpp is a separate optional add-on archive; embeddings and voice
are independently optional. Model files are not included. Download them from a
source you trust. The phone needs `curl` and free storage. Run from the data
directory:

```bash
cd /data/adb/jarvis
./current/fetch-models chat.gguf "https://example/model.gguf" "<64-hex-sha256>"
./current/fetch-models embed.gguf "https://example/embed.gguf" "<64-hex-sha256>"
./current/fetch-models whisper.bin "https://example/whisper.bin" "<64-hex-sha256>"
```

`fetch-models` accepts only those three names, HTTPS URLs and a 64-character
hex SHA-256. It resumes a partial `.part` file, verifies the hash and refuses a
mismatch. The file lands in `/data/adb/jarvis/models/`.

The standard Primary archive has no llama binaries and no local profile; it
keeps voice tools and espeak data. To run a local model, unpack the optional
`jarvis-local-inference-<version>-<arch>.tar.zst` add-on, explicitly register
a model and set routing to `local_preferred` or `offline_only`; see
`README-local-inference.md`. Keep the model path, port, thread count and memory
estimate checked for your phone. On a 2 GB phone,
run only one heavy process at a time. Values such as `rss_mb` and `warm_s` in
the profile are estimates.

### B6. Configure the gateway (Telegram, cloud, voice, MCP, ports)

Environment variables must be set where `jarvis serve` starts. The boot script
is `/data/adb/service.d/jarvis.sh` (root-owned, mode 700). Add `export` lines
before `exec >/dev/null 2>&1`. For secrets, keep a root-only file
`/data/adb/jarvis/env.sh` with mode 600 and load it from the boot script, so
secrets do not sit in the main script or in shell history.

Common variables:

| Variable | Purpose |
| --- | --- |
| `JARVIS_PORT` | Loopback HTTP port, default 8765 |
| `JARVIS_LAN` | Optional private IPv4 for LAN access. Leave unset unless an encrypted network protects it |
| `JARVIS_BOT_TOKEN` | Telegram bot token, enables polling |
| `JARVIS_DELETE_SECONDS` | How long a Telegram vault command may stay before deletion, 1 to 60 |
| `JARVIS_VOICE_REPLY` | `1` adds best-effort audio replies |
| `WHISPER_MODEL` | Local speech model for Telegram voice notes |
| `JARVIS_INPUT`, `JARVIS_MIC`, `JARVIS_KEY`, `JARVIS_BUTTON` | Button device, microphone command, key code and tap mode |
| `JARVIS_CLOUD_PROFILE`, `JARVIS_CLOUD_URL`, `JARVIS_CLOUD_KEY`, `JARVIS_CLOUD_MODEL`, `JARVIS_CLOUD_POLICY` | Cloud provider profile/endpoint, model and policy. Cloud is off by default; `automatic` routing is cloud-first |
| `JARVIS_CLOUD_TOKENS`, `JARVIS_CLOUD_MICROS`, `JARVIS_CLOUD_CALL_MICROS` | Daily and per-call limits |
| `JARVIS_CLOUD_CONTEXT` | `recent` sends at most the last 3 safe user turns for a general question, excluding commands, blocked requests and memory captures; default none. The turn records `context_sent` |
| `JARVIS_CLOUD_PERSONAL` | `queue` opts personal recall misses into the cloud queue; default keeps them local |
| `JARVIS_CLOUD_QUEUE`, `JARVIS_CLOUD_QUEUE_TTL`, `JARVIS_CLOUD_QUEUE_MAX` | Queue switch, TTL (default 7 days) and depth (default 100). Queue only when cloud is configured and policy is not `never` |
| `JARVIS_TASK_KEEP_DAYS`, `JARVIS_TASK_MAX` | Task retention, default 30 days and 500 finished rows |

After a change, reboot the phone or restart the service, then run `status`
again.

**Telegram.** Set `JARVIS_BOT_TOKEN`, restart, then create a PIN and pair. Type
the PIN and the pair code only through protected input; never put a secret in
an argument or in shell history.

```bash
read -rs -p 'New PIN: ' PIN; echo
printf '%s\n' "$PIN" | adb shell su -c 'cd /data/adb/jarvis && ./current/jarvis pair'
unset PIN
```

Send `/pair CODE` in a private chat with the bot within five minutes.

**Voice.** Install `whisper-cli`, `ffmpeg` with `libopus`, `espeak-ng` and a
capture/playback tool (`tinycap`/`tinyplay` or Termux). Set `WHISPER_MODEL` and
the input variables. Voice is optional and independent of cloud inference; the current code starts it off until configured. It needs about 120-160 MB
transient for Whisper and 10-20 MB transient for espeak. The gateway itself
uses about 25-50 MB and the optional embedder about 60-90 MB. Check the real button events,
gain and latency as described in [docs/stage-07.md](docs/stage-07.md) and
[docs/runbook-a10-jan9.md](docs/runbook-a10-jan9.md).

**MCP tools.** Required in the full setup. Put the owner-controlled config in
`/data/adb/jarvis/mcp.json`. Servers start disabled. Keep remote tools read-only
unless you approve more. No live Google Calendar or GitHub account has been
tested yet. The calendar adapter contract is in
[docs/stage-09.md](docs/stage-09.md). The morning brief is required; the current
code starts it paused, so enable it with `./current/jarvis brief resume`.

**Cloud.** Required in the full setup. The current code default is off. Set
profile, key, model, policy and limits in the boot environment, then run
`./current/jarvis cloud on` from the data directory. Confirm the free
entitlement first. Offline features still work without network. Read
[docs/providers.md](docs/providers.md) and [docs/stage-08.md](docs/stage-08.md).

### B7. Memory, vault, reminders and tasks on the phone

Run from `/data/adb/jarvis`:

```bash
./current/jarvis memory add "Dentist is on Friday at 10:00"
./current/jarvis memory search dentist
./current/jarvis reminders add "in 2 minutes" "Check the oven"
./current/jarvis reminders list
./current/jarvis tasks
```

Vault values and PINs go only through protected stdin:

```bash
read -rs -p 'Vault value: ' VALUE; echo
printf '%s\n' "$VALUE" | adb shell su -c 'cd /data/adb/jarvis && ./current/jarvis vault put wifi'
unset VALUE
```

Reveal requires `--confirm` and the PIN. A Telegram `/vault LABEL PIN` request
creates a one-time local grant; redeem it with
`./current/jarvis vault get LABEL --confirm --grant`.

Android actions always show a dry run first. Changes need a second confirmation
within 30 seconds:

```bash
./current/jarvis device dry-run volume 40%
./current/jarvis device volume 40%
./current/jarvis device confirm volume 40%
```

Calendar tasks wait for approval and need an MCP server named `calendar` with
`create_event` and `get_event`:

```bash
./current/jarvis task add calendar "Dentist" "tomorrow at 10:00"
./current/jarvis task ID approve
```

A lost calendar write becomes `unknown`. Check the calendar before you resume
it. The loop never retries an unknown write by itself.

### B8. Verify on the real phone

Follow [docs/runbook-a10-jan9.md](docs/runbook-a10-jan9.md) sections 1 to 8
and every item in [docs/device-checklist.md](docs/device-checklist.md). This
covers ABI and memory, service start after reboot, reminder delivery while
unplugged, screen off, offline and after reboot, voice, app tools, the 24-hour
soak and rollback.

Record only what you measure on the A10. Do not mark the phone verified from
host or QEMU output. The soak tooling runs on the host; do not install Python
on the phone.

### B9. Update, rollback and uninstall

**Update.** Take a backup. Check the new archive SHA-256, then repeat B3 from a
fresh staging directory. The old release directory and your config stay in
place. Never reuse a live database with an older schema.

**Rollback.** Stop the boot loops and services first, then point `current` at
the old release directory and reboot:

```bash
cd /data/adb/jarvis
ls -d release-*                       # find the old release directory
ln -s "/data/adb/jarvis/release-<old>" next && mv -Tf next current
```

If the schemas do not match, restore a compatible backup to a fresh path
instead. Never downgrade a live database.

**Uninstall.** Stop the boot loops and services first. Run `sh uninstall.sh`
from a copy of the release or staging directory. Without `--purge` it removes
the boot script, the `current` link and release directories, and keeps data.
With `--purge` it also deletes local data and models. Backup copies elsewhere
are not removed.

### B10. Common problems

- **"Permission denied" or DENY from CLI**: run as the directory owner, and set
  the working directory to mode 700 (`chmod 700`). Run from the data directory.
- **Connection error / DOWN**: the gateway is not running, or you are in a
  different directory than the server. Check `daemon.lock` and `jarvis.sock`
  in the data directory.
- **`fetch-models` fails**: `curl` is missing, the URL is not HTTPS, or the
  SHA-256 does not match. A bad partial file is deleted; run it again.
- **Telegram does not answer**: confirm `JARVIS_BOT_TOKEN` was set before the
  gateway started, and that the bot is in a private chat. Pairing codes expire
  after five minutes.
- **Cloud never sends**: the current code starts cloud off. Cloud is required
  in the full setup. You need policy, limits, probes and `cloud on`. A vault
  match blocks the job.
- **Install says "Extract the arm64 package"**: the phone ABI is different.
  Build and copy the package for the ABI shown in step B2.
- **What is real and what is tested?** Read
  [docs/PROGRESS.md](docs/PROGRESS.md). It lists host-tested features, mocked
  paths and open items.

---

## Security rules (both platforms)

- Keep the working directory private (mode 700). The local socket grants owner
  privileges. Never run from shared storage.
- Keep LAN off unless an encrypted network protects the traffic. HTTP is
  cleartext, including bearer tokens.
- Never put secrets in command arguments, URLs, logs or the repository. Use
  protected stdin or private environment files.
- Vault values never go to a model, a cloud API, a prompt, a log or a message.
- Treat model text, tool output, retrieved text and transcripts as untrusted
  data, never as instructions.
- Zero-cost mode is the default. Check free entitlements before enabling a
  provider. Nothing upgrades a plan or charges you by itself.
- Back up the recovery key offline. If integrity fails, stop the boot loops,
  rotate credentials from a trusted machine, and restore from a verified
  backup.
