# Galaxy A10 hardware validation checklist

Not executed in this session. Each item needs an owner-observed result on the
real device. Record pass/fail, date, LineageOS/Magisk version and measurements.

## Device B — X Cortex build and install

- [ ] `cortexd` builds for `aarch64-linux-android` (and `armv7` if required).
- [ ] Binary starts under Termux and as root; no glibc-only dependency.
- [ ] `/data/adb/jarvis-cortex` is mode 700; `cortex.db` and `graph.db` 600.
- [ ] Magisk `service.d` boot script starts `cortexd extension` after boot.
- [ ] Service survives 1 h idle; no battery-optimization kill.
- [ ] Process uses no public listening interface; port 9844 reachable only on
      LAN/Tailscale.

## Pairing and transport

- [ ] Fresh pairing between Device A and Device B succeeds over home Wi-Fi.
- [ ] `nodes test` succeeds over Tailscale (private, no Funnel).
- [ ] `nodes test` fails cleanly when Tailscale is off and Wi-Fi is off.
- [ ] Revoked peer is rejected.
- [ ] Oversized/garbage frames are rejected without crashing either side.

## Functional

- [ ] Save fact on A, sync to B, restart both, query on B returns fact + source.
- [ ] Correct fact on A while B is off; present query on A shows corrected
      value; after reconnect B shows corrected value and old value in history.
- [ ] Delete memory on A; graph edges and search results disappear on B.
- [ ] Vault canary string never appears in `graph.db`, `cortex.db`, logs or
      network captures.
- [ ] Unknown tool or unauthorized external write is refused.
- [ ] Workflow wait/approval survives process kill; resume does not repeat.
- [ ] Device A chat, rules, reminders work with Device B powered off.

## Benchmarks (run on each phone, release build)

- [ ] Idle RSS of `cortexd` (target < 80 MiB).
- [ ] Peak RSS during 1k / 10k / 50k / 100k record sync (target < 150 MiB for
      graph/retrieval).
- [ ] Sync time per batch, where UFS/eMMC limits apply.
- [ ] Graph search, 2-hop traversal and context packet latency.
- [ ] Cold/warm local model startup and inference (only if a model is enabled).
- [ ] 24 h background survival and battery drain (%/h).
- [ ] Thermal behavior during sync and workflow burst (battery temperature);
      no Android thermal limits disabled.
- [ ] Behavior when `MemAvailable` drops near 350 MiB: heavy task deferred,
      critical health check still answers.

## Results log

| Date | Device | Test | Result | Notes |
|---|---|---|---|---|
| | | | | |
