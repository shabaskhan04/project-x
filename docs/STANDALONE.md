# Install Project-X R1 from GitHub Releases

The [v0.1.0 release](https://github.com/shabaskhan04/project-x/releases/tag/v0.1.0) bundles the Rust gateway and llama.cpp server. Choose one installer. You can skip every external account prompt and use X offline after the model download.

| Platform | Requirements | Verification |
| --- | --- | --- |
| Linux | Recent x86-64 glibc distribution, Bash, curl and sha256sum | Local installation, download, inference and restart tested |
| Android | Android 9+, ARM64 or ARMv7 Termux, Bash, curl and sha256sum | Experimental. Package contents and CPU architectures verified. Phone testing pending. |

Run as your regular user. Keep the installation in private home storage. On Android, open Termux and run `pkg install curl coreutils` if needed. Allow about **1 GiB of free storage** as a starting estimate, plus extra space for the optional dashboard.

## Download and verify

Choose the command for your device in a fresh Bash terminal. Both use the same release and install under the current user's home directory.

**Linux**

```bash
installer=setup-linux.sh
```

**Android in Termux**

```bash
installer=setup-android.sh
```

**Then run this in the same terminal.** It downloads the selected script and checks its SHA-256 before running it. If any step fails, the installer will not run.

```bash
(
  set -euo pipefail
  base=https://github.com/shabaskhan04/project-x/releases/download/v0.1.0
  mkdir -p "$HOME/project-x-setup/v0.1.0"
  cd "$HOME/project-x-setup/v0.1.0"
  curl -fLO "$base/${installer:?Choose the Linux or Android installer above}"
  curl -fLO "$base/SHA256SUMS"
  grep -F "  $installer" SHA256SUMS | sha256sum -c -
  bash "$installer"
)
```

## First run

1. **Model.** Press Enter to download the [merged R1 model](https://huggingface.co/Kh4n0098/project-x-r1) (about 380 MiB). For an existing copy, enter its absolute file path without quotes. The installer checks the pinned SHA-256. No Hugging Face token or additional adapter is needed. R1 is an optional local chat model with a 700 MB admission estimate; a phone gateway without R1 has no local chat LLM and uses cloud or the offline queue for general questions. The phone also needs about 25-50 MB for the gateway, 60-90 MB for the optional local embedder (bge-small-en-v1.5 Q8), and 10-20 MB transient for espeak or 120-160 MB transient for Whisper when voice is enabled.
2. **Ports and threads.** Defaults are gateway `8765`, model `8090` and two inference threads. Keep both services on loopback. Choose distinct free ports if another instance is running.
3. **Optional services.** Skip Node.js, Groq, Telegram and Supabase for local use. Groq enables sending eligible requests to a cloud provider. A local web dashboard needs Node.js 22+ and a configured Supabase project. Follow the [dashboard guide](VERCEL_DASHBOARD.md) for migrations and owner setup. The installer does not provision external accounts. Embeddings and voice are optional and off by default; voice additionally needs `whisper-cli`, `ffmpeg` and `espeak-ng`.
4. **Verification.** Wait for `Verified gateway and R1`. Setup registers the model, checks a calculation and requests a short generation. A calculator response alone only tests local rules.
5. **Pairing and startup.** Only create a pairing code when you intend to pair your own bot. Keep the PIN private. Linux can enable a user systemd service at login. Android boot startup requires installing and opening Termux:Boot once and allowing background activity. Test a reboot before relying on reminders.

## Daily use

Open a new terminal. If the command is missing, use `bash "$HOME/.local/bin/xcore-r1" status` or add `$HOME/.local/bin` to PATH.

```bash
xcore-r1 status
xcore-r1 models list
xcore-r1 models test r1
xcore-r1 chat "calculate 24 * 7"
```

Look for active model `r1`, local inference and a reply of `168`. Run `xcore-r1` for interactive chat. Use `xcore-r1 setup` to revisit optional credentials. To change model ports or threads, rerun the verified installer.

| Goal | Command |
| --- | --- |
| Start or restart gateway and model | `xcore-r1 start` or `xcore-r1 restart` |
| Check dependencies and services | `xcore-r1 diagnose` |
| Stop a local dashboard preview | `xcore-r1 dashboard stop` |
| Stop gateway and model | `xcore-r1 stop` |

Stopping the server leaves any login or boot preference in place. On Linux, disable automatic login startup with `systemctl --user disable project-x-r1.service`. In Termux, move the `project-x-r1` startup script out of `~/.termux/boot/`.

## Troubleshooting

- **Checksum failure.** Stop and download the matching version again. If the existing model differs, preserve it elsewhere before retrying. Keep checksum verification enabled.
- **Interrupted download.** Rerun the installer to resume. If a stale lock blocks setup, first confirm no installer is running, then use `rmdir "$HOME/.local/share/project-x-r1/.installing"` to remove the empty lock directory.
- **Server fails to start.** Check available memory and ports. Inspect `gateway.log` and `r1.log` under `~/.local/share/project-x-r1/` locally. Redact private content before sharing diagnostics.
- **Missing history.** The standalone launcher uses `~/.local/share/project-x-r1/`. The source launcher `xcore` defaults to `~/.local/share/project-x/`. The rooted [Magisk installation](A10_DEPLOYMENT.md) has its own database. Pick the launcher for the installation you used. Setup does not migrate history automatically.

Keep the data directory private. It can contain credentials, local databases and dashboard tokens. Never attach it to a public issue.
