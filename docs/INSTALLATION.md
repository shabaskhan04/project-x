# Project X V1 Release Candidate 1 — Complete Installation Guide

Release: **v1.0.0-rc.1** (prerelease, not a stable production release)
Verified base commit: `fa8f98c51fe256cfed5ad1c0f18061518a7b0727`
Release page: https://github.com/shabaskhan04/project-x/releases/tag/v1.0.0-rc.1

This guide covers every supported installation path:

1. Linux x86_64 — Primary
2. Android ARM64 — Primary
3. Android ARMv7 — Primary
4. Android ARM64 — Cortex
5. Android ARMv7 — Cortex

It also covers provider setup, Telegram, Tailscale pairing, the dashboard, startup, diagnostics, upgrade, rollback and uninstall.

> **What is verified and what is not.** Host checks, package verification, installer checksum checks and isolated installer lifecycle tests (stub binaries) passed on Linux x86_64. The Android packages were cross-compiled with NDK r26d and verified by `ci/release.sh`. No physical Galaxy A10 test was run. No live provider call was made. See [cortex/FINAL_RELEASE_REPORT.md](cortex/FINAL_RELEASE_REPORT.md).

## 0. Download and verify assets

Base URL: `https://github.com/shabaskhan04/project-x/releases/download/v1.0.0-rc.1`

| Asset | Platform / role |
| --- | --- |
| `jarvis-0.1.0-linux-x86_64.tar.zst` | Linux x86_64 Primary |
| `jarvis-0.1.0-aarch64.tar.zst` | Android ARM64 Primary |
| `jarvis-0.1.0-armv7.tar.zst` | Android ARMv7 Primary |
| `jarvis-cortex-0.1.0-aarch64.tar.zst` | Android ARM64 Cortex |
| `jarvis-cortex-0.1.0-armv7.tar.zst` | Android ARMv7 Cortex |
| `jarvis-local-inference-0.1.0-aarch64.tar.zst` | Optional local inference add-on, ARM64 |
| `jarvis-local-inference-0.1.0-armv7.tar.zst` | Optional local inference add-on, ARMv7 |
| `unified-install.sh` | Android unified installer |
| `setup-wizard.sh` | Role-first setup wizard |
| `INSTALLATION.md` | This guide |
| `TESTING_GUIDE.md` | First real-world test guide |
| `SHA256SUMS` | Checksums for all assets except this checksum file and the bundle |
| `project-x-v1.0.0-rc.1.tar.gz` | Complete offline distribution bundle |

Verify a downloaded file on Linux or Android:

```bash
grep -F "  jarvis-0.1.0-linux-x86_64.tar.zst" SHA256SUMS | sha256sum -c -
```

A checksum mismatch means stop and download the asset again. Never run an installer after a failed checksum.

**Optional requirements per feature**

| Feature | Required? | Needs |
| --- | --- | --- |
| Offline rules, memory, reminders, calculations | Always available | Nothing extra |
| Cloud conversation and agents | Recommended (BYOK) | One provider API key and network |
| Telegram bot | Optional | Bot token from `@BotFather` |
| Dashboard | Optional | Supabase project, Node.js 22+ or Vercel, HTTPS tunnel for direct mode |
| Cortex (Device B) | Optional | Second rooted Android device, private network |
| Voice | Optional | `whisper-cli`, `ffmpeg`, `espeak-ng`, microphone tool, `WHISPER_MODEL` |
| Local conversational model | Optional add-on | Local inference archive, extra RAM/storage, GGUF model |
| Google / MCP tools | Optional | Owner OAuth client or MCP server config |

No local conversational model is required for the standard cloud-first install.

## 1. Linux x86_64 — Primary (including Omarchy/Arch)

Requirements: x86_64 Linux with glibc, Bash, `curl`, `sha256sum`, `zstd`, about 1 GB free disk, 2 GB RAM recommended. No root and no compiler are needed.

```bash
# On Omarchy/Arch, install extraction and download tools if missing:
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

What `scripts/install-linux.sh` does:

- Detects architecture, available RAM and free space (warns or stops when below limits).
- Verifies the package `SHA256SUMS` before copying.
- Copies the package to `~/.local/share/project-x/app` (or `$XCORE_HOME/app`), mode 700.
- Installs the `xcore` launcher in `~/.local/bin`.
- Runs first-time setup and prints the next commands.

First-time setup is interactive. Press Enter at any prompt to stay offline and add the service later with `xcore configure`. The setup collects the owner profile, cloud provider (optional), Telegram (optional), Supabase dashboard settings (optional), embeddings, voice, MCP, Google and LAN settings. API keys are entered hidden and stored only in the private mode-600 env file or sealed provider store.

After setup, open a new terminal:

```bash
xcore status
xcore chat "calculate 24 * 7"
xcore diagnose
```

Expected: the calculation returns `168` even without a provider key. If `xcore` is not found, add `~/.local/bin` to `PATH` and open a new terminal.

**Data locations**

- Data directory: `~/.local/share/project-x` (or `$XCORE_HOME`), mode 700.
- Settings: `env.sh` (mode 600). Provider keys: sealed in `gateway.db` with `gateway.key` (mode 600).
- Logs: `gateway.log`, `dashboard.log` in the data directory. No vault values.
- Backup: `xcore backup` writes a mode-600 JSON archive. `xcore restore FILE` restores it.

**Linux commands**

| Goal | Command |
| --- | --- |
| Chat | `xcore` or `xcore chat "question"` |
| Start / stop / restart | `xcore start` · `xcore stop` · `xcore restart` |
| Status / diagnostics | `xcore status` · `xcore diagnose` |
| Configure / reconfigure | `xcore configure` |
| Providers and routing | `xcore providers` · `xcore routing` · `xcore models` |
| Verify provider | `xcore verify-cloud` (non-billable) · `xcore verify-cloud --authorize` |
| Dashboard preview | `xcore dashboard` · `xcore dashboard stop` |
| Backup / restore | `xcore backup [file]` · `xcore restore FILE` |
| Update | Extract a newer package and run its `scripts/install-linux.sh` (data kept) |
| Rollback | Extract the previous package and run its installer (data kept) |
| Uninstall | `xcore uninstall` (keeps data) · `xcore uninstall --purge` (deletes data) |

## 2. Android ARM64 — Primary

Requirements: rooted Android 9+ ARM64 device, Magisk `service.d`, required tools (`sh`, `zstd` or `tar --zstd`, `tar`, `sha256sum`, `awk`, `sed`, `mktemp`, `cp`, `mv`, `chmod`, `ln`, `cat`, `rm`, `id`, `timeout`, `cut`, `stat`). Check the ABI with `getprop ro.product.cpu.abilist`: it must contain `arm64-v8a`.

On the laptop:

```bash
base=https://github.com/shabaskhan04/project-x/releases/download/v1.0.0-rc.1
mkdir -p project-x-rc1 && cd project-x-rc1
for f in SHA256SUMS unified-install.sh setup-wizard.sh \
  jarvis-0.1.0-aarch64.tar.zst \
  jarvis-cortex-0.1.0-aarch64.tar.zst; do
  curl -fLO "$base/$f"
done
adb push . /data/local/tmp/project-x
```

On the device:

```bash
adb shell
su
cd /data/local/tmp/project-x
sha256sum -c SHA256SUMS
sh unified-install.sh --role primary --archive-dir /data/local/tmp/project-x
sh /data/adb/jarvis/current/setup-wizard.sh
```

The installer detects the ABI, verifies the archive checksum and `ABI` file, extracts with `zstd`, validates the archive checksums, installs Primary to `/data/adb/jarvis` (fallback `/data/local/jarvis`), runs `jarvis selftest` and `jarvis doctor`, writes the Magisk boot script `/data/adb/service.d/jarvis.sh`, and keeps the wizard at `/data/adb/jarvis/current/setup-wizard.sh`.

In the wizard choose `1) X Core - Primary`. It prints measured hardware values, collects the owner profile, provider (or skip), model discovery/manual model, optional per-role overrides, Telegram/dashboard/integration settings, optional startup and verification. The packaged wizard uses the installed `jarvis` CLI; no source checkout is needed.

After installation, reboot or run the boot script. Check:

```sh
cd /data/adb/jarvis/current
./jarvis status
./jarvis doctor
./jarvis selftest
```

## 3. Android ARMv7 — Primary

Same steps as section 2 with the ARMv7 files. The ABI list must contain `armeabi-v7a` (and not `arm64-v8a`).

Laptop downloads:

```bash
base=https://github.com/shabaskhan04/project-x/releases/download/v1.0.0-rc.1
mkdir -p project-x-rc1 && cd project-x-rc1
for f in SHA256SUMS unified-install.sh setup-wizard.sh \
  jarvis-0.1.0-armv7.tar.zst \
  jarvis-cortex-0.1.0-armv7.tar.zst; do
  curl -fLO "$base/$f"
done
adb push . /data/local/tmp/project-x
```

On the device:

```bash
adb shell
su
cd /data/local/tmp/project-x
sha256sum -c SHA256SUMS
sh unified-install.sh --role primary --archive-dir /data/local/tmp/project-x
sh /data/adb/jarvis/current/setup-wizard.sh
```

The installer selects `jarvis-0.1.0-armv7.tar.zst` from the detected ABI. All paths, commands, upgrade, rollback and uninstall are the same as ARM64.

## 4. Android ARM64 — Cortex

X Cortex is Device B. It never asks for or stores cloud API keys. Requirements: rooted Android 9+ ARM64 device, Magisk `service.d`, the same required tools as Primary, and private network reachability to Primary (Wi-Fi LAN or Tailscale; no Funnel).

Laptop downloads (if not already done):

```bash
base=https://github.com/shabaskhan04/project-x/releases/download/v1.0.0-rc.1
mkdir -p project-x-rc1 && cd project-x-rc1
for f in SHA256SUMS unified-install.sh setup-wizard.sh \
  jarvis-cortex-0.1.0-aarch64.tar.zst; do
  curl -fLO "$base/$f"
done
adb push . /data/local/tmp/project-x
```

On the device:

```bash
adb shell
su
cd /data/local/tmp/project-x
sha256sum -c SHA256SUMS
sh unified-install.sh --role cortex --archive-dir /data/local/tmp/project-x
sh /data/adb/jarvis-cortex/setup-wizard.sh
```

The installer selects `jarvis-cortex-0.1.0-aarch64.tar.zst`, verifies checksums and ABI, backs up an older `cortexd` as `cortexd.prev`, installs to `/data/adb/jarvis-cortex` (fallback `/data/local/jarvis-cortex`), writes the Magisk boot script `/data/adb/service.d/jarvis-cortex.sh`, and retains the wizard, `start-cortex.sh` and installer scripts in the prefix.

In the wizard choose `2) X Cortex - Secondary`. It asks for device name, primary private address (`host:port`), listen address (`0.0.0.0:9844`), storage and identity paths, RAM reserve (default 350 MB), heavy concurrency (1–2), graph depth, agent mode (`cloud` or `deterministic`) and tick interval. It generates `node.der` and `key.der` with OpenSSL when available, validates each value, writes `cortex.env` mode 600 with export-safe single-quoted values, and optionally accepts a copied Primary `node.der` as `peer.der`.

## 5. Android ARMv7 — Cortex

Same steps as section 4 with the ARMv7 Cortex archive. The ABI list must contain `armeabi-v7a`.

```bash
base=https://github.com/shabaskhan04/project-x/releases/download/v1.0.0-rc.1
mkdir -p project-x-rc1 && cd project-x-rc1
for f in SHA256SUMS unified-install.sh setup-wizard.sh \
  jarvis-cortex-0.1.0-armv7.tar.zst; do
  curl -fLO "$base/$f"
done
adb push . /data/local/tmp/project-x
```

On the device:

```bash
adb shell
su
cd /data/local/tmp/project-x
sha256sum -c SHA256SUMS
sh unified-install.sh --role cortex --archive-dir /data/local/tmp/project-x
sh /data/adb/jarvis-cortex/setup-wizard.sh
```

The installer selects `jarvis-cortex-0.1.0-armv7.tar.zst`. Paths and commands are the same as ARM64.

## 6. Optional local inference add-on (ARM64 or ARMv7)

This add-on is optional. Standard cloud-first operation does not need it, it is not started by default, and it contains no GGUF model.

Download the matching archive and `SHA256SUMS`, then:

```sh
sh unified-install.sh --role primary --with-local --archive-dir /data/local/tmp/project-x
# or for Cortex:
sh unified-install.sh --role cortex --with-local --archive-dir /data/local/tmp/project-x
```

The add-on is installed to `current-addon/`. To use it:

1. Copy a GGUF model into `models/` inside the add-on directory, or fetch it with `fetch-models` (SHA-256 required).
2. Start `llama-server --host 127.0.0.1 --port 8090 -m models/chat.gguf` manually or register it with `jarvis models add ...`.
3. Choose routing mode `local_preferred` or `offline_only`. `automatic` is cloud-first and does not start a local model.

## 7. Provider setup (BYOK)

Supported kinds: `groq`, `gemini`/`google`, `openrouter`, `openai`, `anthropic`, `cerebras`, `xai`, `custom` (OpenAI-compatible) and `local` (optional add-on).

**Interactive wizard:** choose a provider number, type the key hidden, pick a discovered model or type a model ID manually, optionally set daily token/cost and per-call limits (`0` = unlimited), and optionally authorize one synthetic inference test.

**Dashboard:** Settings → Providers adds the provider, model, cost class and limits; Settings → Routing selects the mode and role overrides.

**CLI (installed Primary):**

```bash
xcore providers add groq groq llama-3.3-70b-versatile --key   # key from stdin, never argv
xcore providers enable groq
xcore routing set automatic
xcore cloud on
xcore verify-cloud
```

Policy rules:

- Every cloud provider starts as `cost: unknown`. A key never proves a free account.
- `automatic` and `cost_optimized` never route to an explicitly paid provider. Use `cloud_preferred`, `quality_optimized` or `manual` for paid providers.
- `free_only` routes only to providers the owner explicitly marks `free` (or loopback).
- `offline_only` disables all cloud calls even when keys exist.
- Vault values and secrets are refused before any outbound request.

Never put API keys in command arguments, logs, issues or commits. Key entry uses hidden prompts or stdin. See [cortex/PROVIDER_CONFIGURATION.md](cortex/PROVIDER_CONFIGURATION.md).

## 8. Telegram configuration

1. Create a bot with `@BotFather` and copy the token privately.
2. On Linux, run `xcore configure`; on Android, rerun the setup flow or set the bot token in the private env file. The token is stored in a mode-600 file.
3. Restart the gateway.
4. Pair the owner chat with a hidden PIN prompt. Only the paired owner chat is accepted.

## 9. Dual-device pairing (Primary + Cortex)

Use private Wi-Fi LAN or Tailscale addresses only. Do not enable Tailscale Funnel or router port forwarding for this link.

1. **Create one identity per device.** The Cortex wizard does this. Manually:
   ```sh
   openssl req -x509 -newkey ed25519 -nodes -subj /CN=jarvis.local \
     -addext subjectAltName=DNS:jarvis.local \
     -addext basicConstraints=critical,CA:FALSE \
     -keyout key.pem -outform DER -out node.der
   openssl pkcs8 -topk8 -nocrypt -in key.pem -outform DER -out key.der
   chmod 600 node.der key.der
   rm -f key.pem
   ```
   Default identity paths: Primary `/data/adb/jarvis/identity`, Cortex `/data/adb/jarvis-cortex/state`. Directories mode 700, files mode 600.
2. **Exchange certificates only.** Copy Primary `node.der` to Cortex as `peer.der`; copy Cortex `node.der` to Primary as `peer.der`. Never copy `key.der` to the other device.
3. **Set addresses.**
   - Primary env: `JARVIS_CORTEX=1`, `JARVIS_CORTEX_ADDR=<cortex-ip>:9844`, `JARVIS_CORTEX_DIR=/data/adb/jarvis/identity`.
   - Cortex `cortex.env`: `CORTEX_ADDR=0.0.0.0:9844`, `CORTEX_IDENTITY_DIR=/data/adb/jarvis-cortex/state`, `CORTEX_INFERENCE_PEER=<primary-ip>:9845`, `CORTEX_INFERENCE_DIR=/data/adb/jarvis-cortex/state`, `CORTEX_AGENT_MODE=cloud`.
4. **Enable peer inference on Primary** only when wanted, through `POST /v1/cortex/peer` (`inference_enabled` / `embedding_enabled`). Daily token quotas apply.
5. **Test.**
   ```sh
   cortexd nodes pair <primary-ip>:9844
   cortexd nodes test <cortex-ip>:9844
   # On Primary:
   xcore nodes test
   xcore nodes status
   ```

A missing, changed or revoked `peer.der` fails the handshake. Primary keeps working when Cortex is offline. Full detail: [cortex/PAIRING.md](cortex/PAIRING.md).

## 10. Dashboard deployment

**Local preview** (from a repository checkout, Node.js 22+):

```bash
cd dashboard
npm ci
npx tsc --noEmit
npm run build
npm start
```

**Vercel (hosted):**

1. Create a Supabase project. Run both SQL migrations from `supabase/migrations/` in order.
2. Create the owner Auth user, copy its UID and disable new sign-ups.
3. On Primary, create a gateway token:
   ```sh
   ./current/jarvis token new --scope admin,tasks,status,chat,time,memory:read,memory:write,worker > dashboard-token.json
   chmod 600 dashboard-token.json
   ```
4. Keep the gateway on loopback. Start one outbound HTTPS tunnel to `127.0.0.1:8765` (Cloudflare Tunnel or Tailscale Funnel for the dashboard path).
5. Import the repository on Vercel, Root Directory `dashboard`, Node 22+.
6. Add server-side environment variables: `SUPABASE_URL`, `SUPABASE_ANON_KEY`, `OWNER_ID`, `JARVIS_GATEWAY_URL`, `JARVIS_GATEWAY_TOKEN`.
7. Deploy and sign in with the owner account.

The gateway token and provider keys stay server-side. See [cortex/UNIFIED_DASHBOARD.md](cortex/UNIFIED_DASHBOARD.md).

## 11. Automatic startup

- **Linux:** the wizard offers an optional `systemd --user` unit (`~/.config/systemd/user/xcore.service`). Or use `xcore start` manually / add a login command.
- **Android Primary:** Magisk runs `/data/adb/service.d/jarvis.sh` after boot.
- **Android Cortex:** Magisk runs `/data/adb/service.d/jarvis-cortex.sh` after `sys.boot_completed` (20 s delay).

Automatic startup on physical Android is not yet verified on hardware. Test a reboot before relying on reminders.

## 12. Diagnostics

```sh
# Linux
xcore status
xcore diagnose
xcore verify-cloud
xcore nodes status

# Android Primary
cd /data/adb/jarvis/current && ./jarvis status && ./jarvis doctor && ./jarvis selftest

# Android Cortex
cortexd health --db /data/adb/jarvis-cortex/state/cortex.db --graph /data/adb/jarvis-cortex/state/graph.db
cortexd nodes status
```

Logs: Linux `~/.local/share/project-x/gateway.log`; Android `/data/adb/jarvis/` and `/data/adb/jarvis-cortex/state/cortex.log`. Logs never contain vault values or API keys.

## 13. Upgrade, rollback and uninstall

**Linux:** extract the newer package and run its `scripts/install-linux.sh`. Data stays. Roll back with the previous package installer and `xcore restore FILE` if needed. `xcore uninstall` keeps data; `xcore uninstall --purge` removes it.

**Android Primary:**

```sh
su -c 'sh unified-install.sh --role primary --action upgrade --archive-dir /data/local/tmp/project-x'
su -c 'sh unified-install.sh --role primary --action rollback'
su -c 'sh unified-install.sh --role primary --action uninstall'
```

Upgrade keeps data, provider keys, the wizard and earlier `release-*` directories. Rollback switches `current` to the previous release. Uninstall removes the boot service; personal data stays unless removed separately.

**Android Cortex:**

```sh
su -c 'sh unified-install.sh --role cortex --action upgrade --archive-dir /data/local/tmp/project-x'
su -c 'sh unified-install.sh --role cortex --action rollback'
su -c 'sh unified-install.sh --role cortex --action uninstall'
```

Upgrade keeps `cortex.env` and identity files. Rollback restores `cortexd.prev`. Uninstall removes the service script and the Cortex prefix, including derived state; copy `state/` aside first if it is needed.

## 14. Troubleshooting

| Problem | Fix |
| --- | --- |
| Checksum mismatch | Delete the asset, download again, verify before install. |
| `zstd is required` on Android | Install `zstd` or a tar with `--zstd`; do not extract with a different tool. |
| `Run as root` | Run `su` first on Android. Linux needs no root. |
| `Unsupported CPU architecture` | Packages exist only for ARM64 and ARMv7 on Android and x86_64 on Linux. |
| Gateway not ready | Run diagnostics and read `gateway.log`. Check port 8765. |
| Provider rejected key | Re-enter the key hidden. Run `xcore verify-cloud`. |
| Cloud skipped | Check routing mode, provider enabled, cost class and `xcore cloud on`. |
| Cortex cannot connect | Check private network, `CORTEX_ADDR`, `peer.der` mode 600 and `cortexd nodes test`. |
| Dashboard `Direct mode is off` | Set `JARVIS_GATEWAY_URL` and `JARVIS_GATEWAY_TOKEN` on Vercel, then redeploy. |
| Dashboard shows stale values | Primary unreachable; last values keep their timestamp and stale badge. |
| Boot service not running after reboot | Check Magisk `service.d` and the log file. Physical boot is not yet verified. |

More help: [cortex/TROUBLESHOOTING.md](cortex/TROUBLESHOOTING.md), [cortex/REMAINING_LIMITATIONS.md](cortex/REMAINING_LIMITATIONS.md).
