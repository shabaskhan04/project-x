# Stage 16 operations

## Build and verify

On Linux x86_64 use the Stage 0 toolchain, NDK r26d, cargo-ndk on PATH, both Android Rust targets, Python 3.11+, GNU tar, zstd, curl, CMake and a C/C++ compiler. Set ANDROID_NDK_HOME if the NDK lives outside ~/android-ndk/android-ndk-r26d. Run `./build-release.sh` from the repository. It caches three checksum-pinned source archives in target/j16. Keep the checkout, build cache and toolchain private. Record the printed archive digests independently. Run `cargo audit`, `scripts/check.sh` and `cargo test --release --workspace --locked` before distribution.

Build the host binaries with `cargo build --release --locked -p jarvis-gateway -p jarvis-services --bin jarvis --bin jarvisd`. Run `ci/emulate.sh` to prepare ARM BusyBox with Docker and QEMU, then `ci/install.sh`. It tests ARM shell execution with host gateway and supervisor processes and substitutes Android paths and commands. Use `python3 ci/soak.py --smoke` for a quick check or `python3 ci/soak.py` for 24 hours. Keep the laptop awake. The suite uses synthetic data in a private temporary directory and a per-process address space limit. It checks persisted reminder rows, not external notification delivery.

## Install and update

Verify the archive SHA-256 against your trusted build before extracting it. Read `adb shell getprop ro.product.cpu.abilist`. Use aarch64 for arm64-v8a and armv7 for armeabi-v7a only. Extract on the laptop with tar, then copy the contents into a fresh private directory on the phone. Use a trusted root shell via adb or Termux. From that directory run `sh install.sh`. Use `--termux-battery` only if Termux needs a new battery exemption. Review the report and reboot. Root and Magisk service.d support are required for automatic startup. Keep SELinux enforcing.

Work from /data/adb/jarvis (fallback /data/local/jarvis) with umask 077. Run `current/jarvis doctor` and `current/jarvis selftest`. Amber means unverified or degraded. Diagnostics never send test data to providers. Use the stage runbooks to verify external capabilities. Run `current/jarvis pair` separately with private PIN input if Telegram is wanted.

For updates, take a backup and repeat installation from a fresh staging directory. Keep the old release directory and configuration. For rollback, stop both boot loops and services, check schema compatibility, then run `ln -s "$previous_release" next && mv -Tf next current` with the absolute old directory and reboot. Restore a compatible backup to a fresh path for incompatible schemas. Never downgrade a live database. For removal stop the loops and services first and run `sh uninstall.sh` from the original staging directory. Only `--purge` removes local data and models.

## Tasks

The gateway recovers interrupted work at startup. A `running` row becomes
`unknown`, then ready `chat` tasks run in a bounded loop. The loop also runs
every 30 seconds and on demand with `current/jarvis tasks run`. At most 20 tasks
run per pass. Use `current/jarvis tasks` to list work and
`current/jarvis task ID` to read one record.

The gateway prunes finished tasks at startup. `JARVIS_TASK_KEEP_DAYS` sets the
keep window (default 30 days). `JARVIS_TASK_MAX` sets the maximum number of
finished rows (default 500). Open tasks are never removed. Run
`current/jarvis tasks prune` to prune on demand. The task table and its events
are cleared by `jarvis purge --confirm`.

The morning brief is an opt-in task and starts paused. Enable it with
`current/jarvis brief resume`, stop it with `current/jarvis brief pause`, check
it with `current/jarvis brief`, or queue and run one with
`current/jarvis brief run`. It uses only enabled MCP read tools. Configure
defaults `calendar`/`list_events` and `github`/`list_notifications`, or pass up
to four `calls` in a `brief` task. See [Stage 09](stage-09.md).

Use `POST /v1/context/packet` with a `query` and `provider` to get the bounded
approved context for a request before any model call. It returns confirmed
facts separately from unconfirmed records and never returns vault values.

A calendar task always waits for approval. Create one with
`current/jarvis task add calendar "Dentist" "tomorrow at 10:00"`, then approve
it with `current/jarvis task ID approve`. The runner needs an enabled MCP server
named `calendar` with `create_event` and `get_event` tools. See
[Stage 09](stage-09.md) for the adapter contract. A lost write becomes
`unknown`; check the calendar before you resume it. No live calendar service
was tested on the host.

## Models, providers and the Linux worker

Use `JARVIS_CLOUD_PROFILE` to select a documented provider profile from
[providers.md](providers.md). A profile fills only the API format and HTTPS
endpoint. You must still provide a key, model, free-entitlement check, policy,
limits and `jarvis cloud on`. Override the endpoint with `JARVIS_CLOUD_API` and
`JARVIS_CLOUD_URL` if needed.

Heavy coding jobs can run on a Linux laptop or Oracle Free with
`python3 tools/worker/worker.py --job job.json --out /private/out`. The worker
uses a disposable checkout, removes remotes, clears credentials, runs an
owner-chosen backend and owner-listed tests, and writes `patch.diff` plus
`report.json`. It never pushes. See [tools/worker/README.md](../tools/worker/README.md).
The A10 keeps the authoritative task if the worker is unavailable.

## Models and recovery

Use `current/fetch-models chat.gguf "$public_https_url" "$trusted_sha256"` from the working directory with curl installed. Repeat to resume. Other names are embed.gguf and whisper.bin. Copy current/profiles/s1.toml to services.toml only after validating the model, path, available memory and port. Adjust the command path for fallback installations. For a new adapter verify its manifest and base model against training-runbook.md, test offline, add the two arguments `--lora` and the verified local adapter path to the chat args, then restart. Remove those arguments to roll back.

Use stage-12.md for encrypted sync setup, recovery key custody and charger checks. Run `current/jarvis snapshot jarvis.db` and restore with `JARVIS_DB=fresh.db current/jarvis restore --from supabase` into a private fresh target. Verify integrity before switching. Rotate provider tokens by issuing replacements, updating the private launcher, restarting and verifying connectivity, then revoking old grants. Revoke compromised tokens immediately. For a lost secondary remove its trust entry on A, provision a new identity and repeat stage-11.md pairing. For a lost primary revoke access, restore to a clean node, rotate credentials and re-pair peers before enabling jobs.

For the quantisation comparison use a disposable node with other engines stopped and port 18094 free. Supply three independently verified files under models named Q4_K_M.gguf, Q4_0.gguf and Q5_K_M.gguf for the same base. Run `current/bench-quant.sh` on charger while monitoring available memory and thermal limits. Compare median tokens/s and peak KiB alongside the quality evaluation. The script makes no automatic selection.
