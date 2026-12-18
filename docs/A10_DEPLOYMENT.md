# Galaxy A10 Deployment

> For an experimental user-space install, follow the [Termux guide](STANDALONE.md). This page covers the rooted Magisk deployment. Keep their data directories separate and avoid running both on the same ports.

The Galaxy A10 is the authoritative Project-X device after migration. This
guide assumes a rooted SM-A105F/DS-class device with Magisk, the Android release
package and a Linux host with `adb`. Use only your own device and synthetic test
data until owner testing is complete.

## Pre-installation backup

1. Stop X on the laptop and run `xcore backup` (mode 600). Keep a copy on a
   separate private medium.
2. On an existing A10 install, back up `/data/adb/project-x/jarvis.db` and
   `/data/adb/project-x/env.sh` privately (never commit them).
3. Export approved Linux personal data with `xcore migrate-export >
   migration.json`, mode 600. This bundle contains no vault, credentials, keys,
   tokens or pending external work.

## Architecture and package selection

```bash
adb shell getprop ro.product.cpu.abi
adb shell getprop ro.build.version.release
```

- `arm64-v8a` -> `dist/jarvis-<version>-aarch64.tar.zst`
- `armeabi-v7a` / 32-bit only -> `dist/jarvis-<version>-armv7.tar.zst`

Verify on the host before transfer:

```bash
cd dist && sha256sum -c SHA256SUMS
```

Each package includes the gateway executable, Android helper engines, release
scripts, configuration templates, migration support, version/commit metadata,
SBOM/dependency manifest, license and rollback instructions. Do not install a
package for the wrong ABI.

## Device checks before install

```bash
adb shell 'getprop ro.product.cpu.abi; free -m; df -h /data'
adb shell 'su -c id'
adb shell 'su -c "magisk -v"'
adb shell getenforce
```

Expected: root via Magisk (`uid=0`), enforcing SELinux, at least ~250 MB free
and enough RAM for the selected models. Record the values in the device
checklist. Do not disable SELinux.

## File transfer and installation

```bash
adb push dist/jarvis-<version>-aarch64.tar.zst /data/local/tmp/
adb shell 'su -c "cd /data/local/tmp && sha256sum -c SHA256SUMS"'
adb shell 'su -c "sh /data/local/tmp/release/install.sh"'
```

If the package must be extracted first, extract it on the host or device and
run `release/install.sh` as root; the installer verifies the archive, copies to
`/data/adb/project-x`, creates the private data directory and installs the
`jarvis`/`jarvisd` service scripts. Follow the exact package README if the
layout differs. Never extract packages directly into `/sdcard` (world-readable).

## Permissions and SELinux

Use the installer's permission step. Data must stay private (directory 700,
database/env files 600), with SELinux labels appropriate for the Magisk service
domain. Do not run the gateway from shared storage or set SELinux permissive.
Verify no credentials or vault values are readable by the shell user:

```bash
adb shell 'su -c "ls -laZ /data/adb/project-x"'
```

## Local database migration

If the phone already has a database from a compatible release, take a private
snapshot first and start the gateway once so forward-only migrations run. Do
not downgrade in place. For a fresh A10 install, initialize the empty database
by starting `jarvisd` once, then import the Linux migration bundle from the
authoritative path:

```bash
adb push migration.json /data/local/tmp/migration.json
adb shell 'su -c "chmod 600 /data/local/tmp/migration.json"'
adb shell 'su -c "/data/adb/project-x/jarvis migrate-import /data/local/tmp/migration.json"'
adb shell 'su -c "shred -u /data/local/tmp/migration.json 2>/dev/null || rm -f /data/local/tmp/migration.json"'
```

The import refuses a non-empty personal database and requires a matching schema
version. Pending reminders, automatic schedules and unfinished tasks from the
laptop are preserved as records but neutralized: no reminder fires and no job
executes after migration. Re-create only the reminders/jobs you want.

## Secure credential reauthorization

Credentials, vault secrets, API keys, OAuth tokens, Telegram bot tokens and the
backup encryption key are not included in the migration bundle. On the A10
enter them privately (hidden prompt or root-only editor) into
`/data/adb/project-x/env.sh` (mode 600), reconnect Google/Telegram/Supabase with
fresh authorization where needed, and re-create any vault entries locally.
Revoke old laptop tokens you no longer use. Never send secrets through Telegram.

## Startup and boot configuration

Enable the installed `jarvisd` service wrapper (Magisk service.d or the
package's boot script) so it starts after boot as root, with the same private
data directory. Start manually once to verify:

```bash
adb shell 'su -c "sh /data/adb/service.d/jarvisd.sh"'
adb shell 'su -c "/data/adb/project-x/jarvis status"'
```

Confirm the gateway reports ready. The A10 is now authoritative: SQLite,
permissions, scheduling, routing, approvals, tools and verification run on the
phone. The laptop can later be enrolled as an optional coding worker only.

## Second A10 as a computing node

The second A10 compute node is required in the full setup. A second A10 with
the same package is **not ready** as a daily computing node.
The `jarvisd cluster` pairing protocol exists and is host-tested, but the
gateway chat path does not call the cluster yet, and the Android package has no
boot service for cluster extension mode. The Python worker daemon is for a
Linux laptop or Oracle Free instance only. Keep the second A10 as a spare or
test device until the cluster is wired into the gateway and tested on two real
phones. See [QUICK_START.md](QUICK_START.md) and [stage-11.md](stage-11.md).

## Physical-button configuration and voice

Configure the physical button mapping in the installed profile (for example
single press chat/voice, long press status, double press reminder cancel).
Test with synthetic input first. Voice requires an authorized microphone/audio
permission and a local STT/TTS engine; confirm cloud speech is refused in
offline-only mode and that audio is not sent to an unauthorized provider. Test
permission denial, timeout and cancellation.

## Model installation

Models are never bundled. The embedding model is required in the full setup.
The local chat model is optional and not needed. Voice requires a Whisper
model. Put GGUF/embedding/whisper models in a private models directory, verify
their published SHA-256, then configure the local model path, context and
threads in `env.sh` and restart. The final fine-tuned Qwen2.5-0.5B-Instruct
GGUF is installed later with the exact steps in `docs/OPERATIONS.md`; do not
install unverified model weights.

## Application testing and reminders

Run the synthetic acceptance scenarios from `docs/LINUX_OWNER_TESTING.md` on
the A10: offline chat, memory recall across restart, calendar find/approve/
recheck/create/read-back, Gmail/Drive/Contacts/GitHub fixtures or live account
when authorized, and Telegram pairing. Confirm reminders fire once at the due
time, survive restart, cancel cleanly, and respect quiet hours for the morning
brief.

## Battery, temperature and 24-hour soak

Record baseline battery and temperature. Disable external services for the
first soak, keep the gateway running for 24 hours with a few reminders,
chat/memory queries and queued offline jobs. Check:

- No crash loop, no runaway CPU or unexplained wakeups.
- Battery drain and device temperature stay reasonable for daily use.
- Database integrity (`pragma integrity_check`) is `ok`; scheduled reminders
  fire once; no duplicate outbox/jobs.
- Logs contain no secrets and stay bounded.

## Rollback and emergency recovery

Keep the previous package and a private backup. To roll back, stop `jarvisd`,
restore the previous package/`jarvis` binary, restore the matching private
database backup only if the schema is compatible, and start the service. If the
device will not boot X, start a root shell, disable the Magisk service script,
copy `/data/adb/project-x/jarvis.db` to private storage, and reinstall a known
good package. Never delete the only copy of the database during recovery.

## Physical verification checklist

- [ ] ABI detected and checksum verified before install.
- [ ] Root/Magisk/SELinux enforcing verified.
- [ ] Private permissions and no world-readable secrets.
- [ ] Fresh start/ready, forward migration checked.
- [ ] Migration bundle imported; pending work neutralized; duplicate reminders/actions absent.
- [ ] Credentials reauthorized securely; old tokens revoked.
- [ ] Boot startup and service restart verified.
- [ ] Physical button and voice (including denial/cancel) verified.
- [ ] Embedding model checksum and indexing verified. Local chat model verified or marked not needed.
- [ ] Calendar approval/recheck/conflict and no duplicate event verified.
- [ ] Telegram text/voice/approval/asynchronous result verified.
- [ ] Reminder delivery and morning brief quiet hours/missed-run verified.
- [ ] 24-hour battery/temperature/integrity soak recorded.
- [ ] Rollback package and backup tested.
