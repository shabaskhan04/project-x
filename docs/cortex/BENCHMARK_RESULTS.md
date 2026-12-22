# Cortex benchmark results

Date: 2026-12-22. Build: `cargo build --release -p jarvis-cortex --bin
cortex-bench`. Host: Linux x86_64 cloud VM, `MemAvailable` about 4,132,000 kB,
idle bench RSS 7,564–9,292 kB. Data: synthetic, 500 entity names (`entity0` …
`entity499`) and 50 fact keys (`fact0` … `fact49`), so only 500 live facts
exist in the graph at every size; larger sizes add history edges, canonical
rows and sync work.

**These are host measurements. They are not Galaxy A10 measurements.** No
phone build or phone run was possible in this VM (NDK and devices missing).
Model inference, real embedding latency, battery and thermal data do not exist
because no production model adapter was wired.

## Commands

```sh
cargo build --release -p jarvis-cortex --bin cortex-bench
./target/release/cortex-bench --records 1000 --records 5000 --records 10000
./target/release/cortex-bench --records 50000
./target/release/cortex-bench --records 100000
```

## Results

| Measure | 1,000 | 5,000 | 10,000 | 50,000 | 100,000 |
|---|---|---|---|---|---|
| Canonical insert (s) | 0.615 | 4.394 | 9.482 | 128.776 | 582.813 |
| Sync (s) | 1.186 | 3.834 | 13.394 | 80.787 | 110.170 |
| Sync records/s | 421.5 | 130.4 | 37.3 | 6.19 | 4.54 |
| Reported applied | 500 | 500 | 500 | 500 | 500 |
| Sync complete | true | true | true | true | true |
| Graph entities / relationships | 500 / 1,000 | 500 / 5,000 | 500 / 10,000 | 500 / 50,000 | 500 / 100,000 |
| Startup (ms) | 14.08 | 18.94 | 19.30 | 20.20 | 8.00 |
| Recovery reopen (ms) | 0.855 | 1.504 | 1.975 | 6.582 | 1.276 |
| Graph search p50 / p95 / max (ms) | 0.190 / 0.241 / 0.250 | 0.410 / 0.500 / 0.504 | 0.390 / 0.676 / 0.882 | 0.563 / 0.960 / 1.576 | 0.263 / 0.480 / 0.505 |
| Keyword retrieval p50 / p95 / max (ms) | 0.031 / 0.062 / 0.136 | 0.151 / 0.601 / 0.816 | 0.251 / 0.429 / 0.475 | 0.092 / 0.301 / 0.572 | 0.043 / 0.070 / 0.242 |
| Semantic path p50 / p95 / max (ms) | 0.134 / 0.369 / 0.369 | 0.239 / 0.384 / 0.384 | 0.398 / 2.736 / 2.736 | 0.706 / 1.349 / 1.349 | 0.208 / 0.446 / 0.446 |
| 2-hop traversal (ms, 1 entity) | 0.250 | 0.390 | 0.878 | 0.864 | 0.932 |
| Context packet build (ms) | 0.756 | 1.330 | 3.784 | 26.281 | 16.575 |
| Context packet items | 0 | 0 | 0 | 0 | 0 |
| Health dispatch (ms) | 0.466 | 1.633 | 1.953 | 11.161 | 12.443 |
| Main DB bytes | 737,280 | 2,211,840 | 4,124,672 | 19,890,176 | 39,931,904 |
| Cortex DB bytes | 90,112 | 90,112 | 90,112 | 90,112 | 90,112 |
| Graph DB bytes | 581,632 | 2,109,440 | 4,014,080 | 20,553,728 | 41,680,896 |
| RSS after run (kB) | 11,428 | 15,076 | 19,304 | 18,804 | 18,736 |

Dictionary notes:
- "Reported applied" is the `applied` counter returned by the existing
  `SyncReport`. The graph relationship count still shows 1,000…50,000 live
  history edges, so the counter is not a total row count.
- The 50,000 run took about 129 s to insert and 81 s to sync. The 100,000 run
  above is the **completion run after the Phase 4 sync fix** (2026-12-22):
  canonical insert took 582.8 s, sync took 110.170 s with `complete:true`, and
  the graph reached 500 entities / 100,000 relationships. The earlier
  incomplete run (stopped at the old 200-batch cap with `complete:false`, 50,250
  relationships, 38.3 s) is superseded and not used in the table. The `applied`
  counter in `SyncReport` is a per-batch counter, not a total row count; the
  completeness evidence is `complete:true`, the final cursor and the 100,000
  relationship count.
- The 100k sync rate (4.54 records/s) is lower than 50k because each synthetic
  fact rewrite creates history edges and the adaptive batch size and 1 ms
  cooperative yield per four batches add fixed overhead; the trade is bounded
  foreground latency during large catch-up.
- Context packet returned 0 items because the synthetic query `"value 42"` does
  not match the generated fact values in the retriever. The build time is real;
  content quality is not measured.
- "Semantic path" uses `FakeEmbedder`; it measures the store path, not a real
  embedding model.
- Idle and peak RSS are `/proc/self/status` `VmRSS` snapshots, not continuous
  peak tracking. "RSS after run" is the process RSS at the end of each size
  loop.
- Traversal is from entity 0 with depth 2 and found 1 entity in every run.

## 100,000-record completion run (2026-12-22)

Command: `cargo build --release -p jarvis-cortex --bin cortex-bench &&
./target/release/cortex-bench --records 100000` on the host VM.
Observed raw fields (abridged): `records: 100000`, `complete: true`,
`graph_entities: 500`, `graph_relationships: 100000`,
`sync_seconds: 110.170495464`, `canonical_insert_seconds: 582.812853107`,
`startup_ms: 8.004698`, `recovery_ms: 1.275982`,
`main_db_bytes: 39931904`, `graph_db_bytes: 41680896`,
`cortex_db_bytes: 90112`, `peak_rss_kb_after_run: 18736`,
`health_dispatch_ms: 12.442655`, `context_packet_ms: 16.575350999999998`.
Host-only numbers; no phone was used.

## What is not measured

- Real Galaxy A10 latency, memory, battery, thermal or 24-hour survival.
- Real local model inference, model startup, tokens/s and first-token latency.
- Real embedding generation.
- Agent execution overhead beyond the structured model-hook path (no model
  available).
- Workflow execution overhead as a separate number; workflow behavior is
  covered by tests, not timed here.
- Simulated network delay and disconnect timing. Disconnect/reconnect is covered
  functionally by the two-process E2E test.
- Phone database sizes under Android filesystem conditions.

## Observed bottleneck

Canonical insertion grows faster than linearly (about 0.62 s for 1k, 4.4 s for
5k, 9.5 s for 10k, 129 s for 50k, 529 s for 100k). Each synthetic fact is a
separate SQLite write with change-feed triggers, WAL sync and no outer
transaction in the benchmark generator. Graph search, keyword retrieval and
packet build stay in the low millisecond range for the sizes tested. No
optimization was applied to production code for these synthetic insert numbers;
a batch import path would be the next optimization to measure.

The existing `sync_all` loop cap of 200 batches (500 records per batch) is a
real limit for very large catch-up: the 100k run did not finish. Raising the cap
or looping until complete with a time budget is a future change.
