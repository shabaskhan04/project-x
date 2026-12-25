# Project X V1 — Release Candidate 1

**Pre-release for real-world testing. Not a stable production release.**

- Base merged main commit: `fa8f98c51fe256cfed5ad1c0f18061518a7b0727`
- Tag: `v1.0.0-rc.1`
- Previous release `v0.1.0` is preserved.

Project X is a cloud-first personal assistant. X Core (Primary) owns identity, canonical memory, the vault, provider keys, routing, reminders and tools. X Cortex (Secondary) runs eight specialized agents and the knowledge graph over a paired mutual-TLS private link and never holds provider keys. Local conversational inference is optional. Offline rules, memory, reminders and the deferred queue work without any provider.

## Downloads

Base URL: `https://github.com/shabaskhan04/project-x/releases/download/v1.0.0-rc.1`

| Asset | Use |
| --- | --- |
| `jarvis-0.1.0-linux-x86_64.tar.zst` | Linux x86_64 Primary (Omarchy/Arch tested path) |
| `jarvis-0.1.0-aarch64.tar.zst` | Android ARM64 Primary |
| `jarvis-0.1.0-armv7.tar.zst` | Android ARMv7 Primary |
| `jarvis-cortex-0.1.0-aarch64.tar.zst` | Android ARM64 Cortex |
| `jarvis-cortex-0.1.0-armv7.tar.zst` | Android ARMv7 Cortex |
| `jarvis-local-inference-0.1.0-aarch64.tar.zst` | Optional local inference add-on (ARM64) |
| `jarvis-local-inference-0.1.0-armv7.tar.zst` | Optional local inference add-on (ARMv7) |
| `unified-install.sh` | Android installer: ABI detection, role selection, checksum verification, upgrade, rollback, uninstall |
| `setup-wizard.sh` | Role-first POSIX setup wizard |
| `INSTALLATION.md` | Complete installation guide for all five supported paths |
| `TESTING_GUIDE.md` | 37 realistic assistant tests with expected behavior |
| `SHA256SUMS` | SHA-256 checksums for the assets above |
| `project-x-v1.0.0-rc.1.tar.gz` | Complete offline distribution bundle (all packages, installers, docs and source bundle) |

Verify with `sha256sum -c SHA256SUMS` before installing. The complete guide is in `INSTALLATION.md` and in the repository at `docs/INSTALLATION.md`.

## Install in short

**Linux x86_64:**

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

First conversation after install: `xcore chat "calculate 24 * 7"` (returns `168` offline).

**Android Primary and Cortex:** push `SHA256SUMS`, `unified-install.sh`, `setup-wizard.sh` and the matching `arm64`/`armv7` archives to `/data/local/tmp/project-x`, verify with `sha256sum -c SHA256SUMS`, then as root:

```sh
sh unified-install.sh --role primary --archive-dir /data/local/tmp/project-x
sh /data/adb/jarvis/current/setup-wizard.sh
# or:
sh unified-install.sh --role cortex --archive-dir /data/local/tmp/project-x
sh /data/adb/jarvis-cortex/setup-wizard.sh
```

Pairing uses mutual TLS over private Wi-Fi LAN or Tailscale (no Funnel). Provider keys are owner-controlled BYOK and never requested on Cortex. No local conversational model is required.

## Verification in this release

- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked --no-fail-fast`: passed (240 passed, 0 failed, 4 ignored).
- `bash scripts/check.sh`: `ALL CHECKS PASSED` (canary leak check clean, `cargo deny check licenses` passed).
- `cargo audit`: no vulnerabilities; existing 9 allowed warnings in `heapless 0.8.0` recorded for owner review.
- `bash ci/release.sh`: all six Android archives passed checksum, manifest, ELF machine, size and no-model checks.
- `sh ci/unified-install-test.sh`: passed full install/configure/upgrade/rollback/restart/environment-propagation/uninstall lifecycle for Primary and Cortex on ARM64 and ARMv7 in isolated temporary roots (stub binaries).
- Linux x86_64 package built, checksum-verified, and tested with a clean package install and offline chat (`calculate 24 * 7` -> `168`).
- Release bundle checksums and published download links verified.

## Not verified yet (honest limits)

- **No physical Galaxy A10 testing.** Android packages were cross-compiled and verified on the host. Physical install, Magisk boot, SELinux, vendor toybox, `zstd` availability, battery, thermal and memory are unverified.
- **No live provider calls.** No owner API credentials were used. Provider tests use fixtures. Run `xcore verify-cloud --authorize` with your own key.
- **No Telegram, Supabase, Google or live web-search calls** were made here.
- Monthly spending limits are not implemented. Daily token, daily cost and per-call limits exist.
- Streaming is chat-only. Research needs a configured search endpoint. Workflow editing is a validated JSON editor. The optional local R1 add-on ships without a model.

See `docs/cortex/FINAL_RELEASE_REPORT.md`, `docs/cortex/REMAINING_LIMITATIONS.md` and `docs/TESTING_GUIDE.md`.
