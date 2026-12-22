# Hardware budget — Galaxy A10 (2 GB RAM, ~1.2 GB available)

Targets are engineering targets to validate on real hardware. None of the
numbers below were measured on a Galaxy A10 in this session. Host benchmark
numbers are in TEST_RESULTS.md and FINAL_REPORT.md and are clearly labelled as
host measurements.

## Initial targets (Device B, Cortex)

| Component | Target |
|---|---|
| Cortex runtime idle RSS | < 80 MiB |
| Graph and retrieval working memory | < 150 MiB |
| Background processing | < 100 MiB |
| Non-model runtime steady state | < 300 MiB |
| Heavy inference concurrency | 1 |
| Default graph depth | 2 |
| Default agent steps | 6 |
| Default delegation depth | 2 |

## Safety reserve

- Default reserve: **350 MiB** free (`Budgets::reserve_mb`), checked against
  `/proc/meminfo` `MemAvailable` before heavy work.
- Existing `jarvis-services::ResourceGovernor` default reserve stays 150 MiB
  for model-service admission; that path is unchanged.
- Dynamic adjustment is supported by changing `Budgets::reserve_mb`; benchmark
  results on the phone should drive the final value.

## Profiles

| Profile | Heavy slots | Background | Notes |
|---|---|---|---|
| LOW_MEMORY | 1 | off | selected when headroom <= reserve, temp > 40.0°C, or battery < 15% discharging |
| BALANCED | 1 | on | default |
| CHARGING | 2 | on | only when headroom permits |
| PERFORMANCE | 2 | on | explicit owner choice |
| EMERGENCY | 1 | off | headroom <= reserve/2, temp >= 45.0°C or battery <= 5% discharging |

`allow_heavy` is false in LOW_MEMORY and EMERGENCY. Thermal thresholds use the
battery temperature sysfs file; unknown sensors do not invent a reading, and
Android thermal protections are never disabled. zRAM/swap is not counted as
available memory.

## Bounded behavior

- Graph: default depth 2, hard cap 4, max 200 nodes per traversal, limit 8 for
  matching entities, 32 edges with evidence in protocol expansion.
- Graph reads use indexed lookups and SQL limits; the full graph is not loaded
  into memory.
- Sync batch default 32 (protocol clamp 1..=500); the feed returns at most 500
  records per call.
- Agent: max steps default 6 hard cap 24; output truncation 8 KiB per tool call;
  working message window 16 entries.
- Protocol: request <= 1 MiB, response <= 512 KiB, 16 HTTP request slots in the
  existing gateway are unchanged.
- SQLite cache size: 4096 KiB for `jarvis.db` (existing), 2048 KiB for
  `cortex.db`; 4096 KiB for graph; WAL and `secure_delete=ON`.

## Benchmark plan on real phones

Run `cortex-bench --records 1000 --records 10000 --records 50000 --records 100000`
on each A10 and record: idle RSS, peak RSS, sync time, search/traversal/context
latency, thermal rise, battery drain, background survival after 24 h.
Release host results for 1,000, 5,000, 10,000, 50,000 and an incomplete
100,000 run are recorded in BENCHMARK_RESULTS.md. Phone results do not exist yet.
