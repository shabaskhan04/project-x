# Upgrade, rollback and Android build notes

This session did not build Android binaries or modify the phone installation
tooling beyond adding `scripts/cortex-android-install.sh`. The steps below are
the intended procedure and must be validated on the two A10 phones using
[HARDWARE_CHECKLIST.md](HARDWARE_CHECKLIST.md).

## Build (host and Android)

Host tools:

```sh
. "$HOME/.cargo/env"
cargo build --release -p jarvis-cortex --bin cortexd
cargo build --release -p jarvis-cortex --bin cortex-bench
```

Android (use the existing NDK setup in `scripts/setup-ndk.sh` and the
repository's cargo-ndk conventions):

```sh
export ANDROID_NDK_HOME=/path/to/ndk
rustup target add aarch64-linux-android armv7-linux-androideabi
cargo ndk -t arm64-v8a -t armeabi-v7a -o target/android/jniLibs \
  build --release -p jarvis-cortex --bin cortexd
```

Bundled SQLite (`rusqlite` `bundled`) and rustls avoid a system OpenSSL and
system SQLite dependency. If an Android target fails to build a dependency,
record the exact error; do not switch to a server database.

## Deploy Device B (Cortex)

1. Copy `cortexd` (aarch64) to the phone and run as root:
   `sh scripts/cortex-android-install.sh` with `CORTEX_BIN` pointing to the
   binary. It installs to `/data/adb/jarvis-cortex` (fallback
   `/data/local/jarvis-cortex`) with mode 700 and a Magisk boot service.
2. Pair using the existing Stage 11 certificate routine:
   generate `node.der`/`key.der` on each device, exchange certificates, run
   `cortexd nodes pair <primary-addr>` and `cortexd nodes pair <cortex-addr>`
   from the two sides, then place `peer.der` mode 600 in both directories.
3. Verify locally: `cortexd health ...` and from Device A:
   `cortexd nodes test <cortex-addr>`.

## Deploy Device A (primary)

No gateway code changes were made in this session. The existing primary binary
and `xcore` commands stay in place. After gateway wiring:
`xcore start --mode primary` remains the default, and `--mode cortex` maps to
the Cortex runtime. Until then, start Cortex with `cortexd extension` on
Device B. Existing schema migration 016 applies automatically when the primary
store opens.

## Pairing, status and removal commands

```sh
cortexd nodes list
cortexd nodes status
cortexd nodes test <addr>
cortexd nodes pair <addr>
cortexd nodes remove
```

`nodes remove` removes the local `peer.der`; revoke the peer on the other side
as well.

## Backup semantics

- Device A `jarvis.db` remains canonical. Existing encrypted Supabase backup
  is unchanged.
- `cortex_changes` is device-local (`DEVICE_LOCAL_TABLES`) and excluded from
  backup; it is rebuilt from canonical tables if missing. After a restore,
  stale feed rows cannot exist because the feed is regenerated from canonical
  rows by triggers as they are restored; as a safe step run
  `cortexd sync --rebuild` on Device B after restoring Device A.
- `cortex.db` and `graph.db` are derived and do not need backup. To rebuild,
  run `cortexd sync --rebuild` (local files) or resync from Device A.

## Upgrade

1. Back up Device A with the existing backup path.
2. Stop the Cortex service: `rm` is not needed; disable the boot script or stop
   the process, back up `cortex.db`/`graph.db` by file copy while stopped.
3. Install the new binary, start it; migration 016 applies to `jarvis.db` on
   first open. `cortex.db`/`graph.db` schemas are additive.
4. Run `cortexd health`, `cortexd sync`, and a `cortexd query` smoke check.

## Rollback

1. Stop both new services.
2. Restore the previous `jarvis.db` binary backup if the old binary cannot read
   schema 16 (SQLite `user_version` rollback is not supported in code). Do not
   hand-edit `user_version` on a live database.
3. Restore the previous binaries on both devices. Cortex databases can be
   deleted; they are derived, and the old system does not use them.
4. Start the old primary; confirm existing tests and chat work without Cortex.
