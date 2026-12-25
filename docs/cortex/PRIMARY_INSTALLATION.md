# X Core (Primary) Installation

X Core is Device A. It owns the assistant identity, Telegram, voice, canonical
SQLite memory, authentication, vault, provider manager, cloud communication,
MCP tools, Android controls, scheduling, approvals, the dashboard gateway,
Cortex communication and final replies. It works without X Cortex.

## 1. Choose the installation path

| Device | Path | Command |
| --- | --- | --- |
| Linux host (development, dashboard, gateway) | source checkout | `sh tools/setup-wizard.sh` |
| Rooted Android (Galaxy A10, ARM64 or ARMv7) | release archive | `sh unified-install.sh --role primary` |
| Existing package directory | release archive | `sh install.sh` (as root) |

The interactive wizard always asks for the device role first:

```
1) X Core - Primary
2) X Cortex - Secondary
```

Choose `1` for this device. The same role-first flow is built into
`tools/unified-install.sh`.

## 2. Primary setup steps (wizard)

1. **Hardware detection** prints measured CPU architecture, Android/Linux
   version, RAM total and available, storage, root, Termux and connectivity.
   Unknown values print as `unknown`; nothing is invented.
2. **Owner configuration** asks for owner name, assistant display name,
   timezone, language and an optional owner PIN (stored as a SHA-256 hash in
   the private wizard profile). The PIN is setup metadata; vault and dashboard
   authentication stay on their existing separate controls.
3. **AI provider configuration** lists Groq, Gemini, OpenRouter, OpenAI,
   Anthropic, Cerebras, xAI and custom OpenAI-compatible endpoints. It supports
   secure hidden key entry, model discovery from the provider models endpoint,
   manual model ID entry, skipping AI entirely, optional daily/per-call limits
   (0 = unlimited) and an optional synthetic inference/streaming test. The test
   asks for explicit authorization and warns that it can use quota or credit.
4. **Intelligence configuration** defaults to one model for all compatible
   tasks. Optional per-role overrides for conversation, reasoning, tools and
   coding are written as `JARVIS_CLOUD_MODEL_<ROLE>` in the private env file.
5. **Integrations** (Telegram, Google, MCP, Supabase backup, voice, Tailscale,
   dashboard, Cortex pairing) are collected by the existing guided
   `xcore.sh setup` in a source checkout. In an installed Android package the
   wizard configures the installed gateway directly through the `jarvis` CLI
   (provider, routing, cloud switch, doctor, `verify-cloud`); no source
   checkout or `xcore.sh` is needed.
6. **Startup** uses the existing launcher and Magisk boot service on Android.
   On a Linux host the wizard can optionally write and enable a systemd user
   service (`~/.config/systemd/user/xcore.service`).
7. **Verification** runs `doctor` and `verify-cloud` (non-billable checks by
   default; live synthetic checks only when authorized).

## 3. Android package installation

From the directory that holds the archives and `SHA256SUMS`:

```sh
su -c 'sh unified-install.sh --role primary'
```

The installer detects `arm64-v8a` or `armeabi-v7a`, verifies the matching
archive checksum when `SHA256SUMS` is present, checks the archive `ABI` file,
and runs the package `install.sh`. It installs to `/data/adb/jarvis` (fallback
`/data/local/jarvis`), validates checksums, runs `jarvis selftest` and
`jarvis doctor`, and writes a Magisk `service.d` boot script.

After installation, run the wizard from the installed package:

```sh
su -c 'sh /data/adb/jarvis/current/setup-wizard.sh'
```

The wizard is POSIX `sh`, not Bash. It stays in every installed release, and
upgrade and rollback keep it accessible at
`/data/adb/jarvis/current/setup-wizard.sh`.

### Rooted Android requirements

- Root (`su`), `/data/adb/service.d` for the boot script (or pass `--boot-dir`).
- `sh` (Android `mksh`), `zstd` (or a `tar` that supports `--zstd`/`-I zstd`),
  `tar`, `sha256sum`, `awk`, `sed`, `mktemp`, `cp`, `mv`, `chmod`, `ln`, `cat`,
  `rm`, `id`, `timeout`, `cut`, `stat`. `getprop` is used when present; `uname`
  is the fallback. The installer checks required tools and stops with a clear
  message when one is missing.
- The installer uses `cp`/`chmod` and `rm`/`ln` instead of `install` or
  `mv -T`, so it does not depend on those toybox extensions.
- Paths: Primary root `/data/adb/jarvis` (`--primary-root`), Cortex prefix
  `/data/adb/jarvis-cortex` (`--cortex-prefix`), boot scripts
  `/data/adb/service.d` (`--boot-dir`). Root directories are mode 700 and
  private files mode 600.

## 4. CLI diagnostics

```sh
xcore setup
xcore status
xcore doctor
xcore verify-cloud
xcore verify-cloud --authorize
xcore providers
xcore models
xcore nodes
xcore nodes status
xcore nodes test
xcore agents
xcore workflows
xcore sync status
xcore check
```

`verify-cloud` prints JSON and never prints credentials. Without
`--authorize` it sends only model-discovery requests. With `--authorize` it
uses synthetic prompts for conversation, structured output, tool calling,
streaming and (when configured) embeddings.

## 5. Upgrade, rollback and uninstall

```sh
# Upgrade Primary (keeps data, provider keys, wizard and earlier releases)
su -c 'sh unified-install.sh --role primary --action upgrade'

# Roll back to the previous Primary release
su -c 'sh unified-install.sh --role primary --action rollback'

# Uninstall the boot service (personal data stays unless removed separately)
su -c 'sh unified-install.sh --role primary --action uninstall'
```

On Linux:

```sh
xcore update
xcore backup
xcore restore /path/to/backup.json
xcore uninstall          # removes launcher; data is kept
xcore uninstall --purge  # also removes private data
```

## 6. Provider credentials and safety

API keys are entered hidden, never echoed and never placed in git or release
archives. The legacy env profile stores them in a mode-600 file outside the
repository (`$XCORE_HOME/env.sh`); the provider manager seals keys in
`gateway.db` with the private `gateway.key`. Vault values are never sent to
cloud providers. See [PROVIDER_CONFIGURATION.md](PROVIDER_CONFIGURATION.md).
