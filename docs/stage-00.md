# Stage 00 laptop checks

Run from the repository root on Linux with stable Rust, Python 3, a C compiler, Docker, qemu-user and an unpacked Android NDK r26 or newer. Set ANDROID_NDK_HOME to the NDK directory. The GitHub workflow shows the full setup.

```sh
rustup target add aarch64-linux-android armv7-linux-androideabi
cargo install --locked cargo-ndk cargo-deny
scripts/check.sh
ci/android.sh
ci/emulate.sh
cargo build --release --bin noop
ci/limits.sh target/release/noop
```

The API 28 hello programs link statically for QEMU. The probe test runs ARM BusyBox shells with host utilities and kernel interfaces. This checks shell execution and JSON only. See [the registry](assumptions.md) for probe fields and device checks.

The limits script takes an executable and arguments available in the repository or Debian trixie-slim. It mounts the working directory read-only, disables networking, permits temporary files in /tmp and propagates the command status. Build tests before invoking it. Peak RSS is the high-water mark reported by wait4, not aggregate concurrent memory.

For native cross-builds, put reviewed CMake source checkouts in sibling directories named llama.cpp, whisper.cpp and espeak-ng. Run `tools/build-engines.sh /path/to/their/parent`. Outputs under target/native are split by ABI and project. This builds the server, whisper CLI and baseline speech executable. Models, voices, language data and release packaging are outside Stage 00.

The dependency-free Rust System adapter supplies monotonic elapsed time, process ID, a two-second TCP connection check against a socket address, and regular file reads up to 64 KiB. Audio reads completed 16-bit little-endian PCM files within that bound. Fake supplies deterministic in-memory results. Secret formatting always redacts its inner value.
