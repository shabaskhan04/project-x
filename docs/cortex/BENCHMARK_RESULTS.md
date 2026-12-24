# Cortex benchmark results

Date: 2026-12-23/24. Build: `cargo build --release --locked -p jarvis-cortex
--bin cortex-bench`. Host: Linux x86_64 cloud VM (no phone). Data: synthetic,
500 entity names (`entity0` … `entity499`) and 50 fact keys (`fact0` …
`fact49`), so only 500 live facts exist in the graph at every size; larger sizes
add history edges, canonical rows and sync work.

**These are host measurements. They are not Galaxy A10 measurements.** The
Android binaries were cross-compiled but not run on a device. Embedding index
size is 0 in these runs because the synthetic records create no text chunks or
vectors; semantic-path latency uses `FakeEmbedder`. The model profile below
measures the Cortex process only; `llama-server` runs as a separate process.

## Commands

```sh
cargo build --release --locked -p jarvis-cortex --bin cortex-bench
./target/release/cortex-bench --records 1000 --records 5000 --records 10000 \
  --records 50000 --records 100000
# per-profile memory measurements (each is a separate run):
./target/release/cortex-bench --records 10000 --profile idle
./target/release/cortex-bench --records 10000 --profile sync
./target/release/cortex-bench --records 10000 --profile embeddings
./target/release/cortex-bench --records 10000 --profile agent
./target/release/cortex-bench --records 10000 --profile model
./target/release/cortex-bench --records 10000 --profile combined
```

## Results (release build, 2026-12-23/24)

All five sizes ran in one process, in this order: 1k, 5k, 10k, 50k, 100k.
Raw output: `/tmp/bench-release.jsonl` (`BENCH_RELEASE_EXIT=0`).

| Measure | 1,000 | 5,000 | 10,000 | 50,000 | 100,000 |
|---|---|---|---|---|---|
| Canonical insert (s) | 0.710 | 5.554 | 13.761 | 146.588 | 815.085 |
| Sync (s) | 1.203 | 6.187 | 11.682 | 68.214 | 160.289 |
| Sync records/s | 415.6 | 80.8 | 42.8 | 7.33 | 3.12 |
| Reported applied | 500 | 500 | 500 | 500 | 500 |
| Sync complete | true | true | true | true | true |
| Graph entities / relationships | 500 / 1,000 | 500 / 5,000 | 500 / 10,000 | 500 / 50,000 | 500 / 100,000 |
| Startup (ms) | 30.12 | 20.36 | 20.31 | 15.29 | 32.34 |
| Recovery reopen (ms) | 1.143 | 2.782 | 1.739 | 2.582 | 2.051 |
| Graph search p50 / p95 (ms) | 0.335 / 0.396 | 0.336 / 0.365 | 0.430 / 0.458 | 0.725 / 1.000 | 0.315 / 0.375 |
| Keyword retrieval p50 / p95 (ms) | 0.058 / 0.075 | 0.094 / 0.211 | 0.114 / 0.351 | 0.087 / 0.144 | 0.092 / 0.104 |
| Semantic path p50 / p95 (ms) | 0.227 / 0.441 | 0.356 / 0.645 | 0.345 / 0.448 | 0.328 / 0.528 | 0.201 / 0.331 |
| Traversal p50 / p95 (ms), 1 entity | 0.163 / 0.212 | 0.324 / 0.344 | 0.240 / 0.325 | 0.279 / 0.312 | 0.254 / 0.301 |
| Context packet build (ms) | 1.338 | 2.335 | 2.010 | 16.266 | 22.775 |
| Context packet items | 0 | 0 | 0 | 0 | 0 |
| Health dispatch (ms) | 1.555 | 2.501 | 2.586 | 12.971 | 26.131 |
| Main DB bytes | 737,280 | 2,211,840 | 4,124,672 | 19,890,176 | 39,931,904 |
| Cortex DB bytes | 90,112 | 90,112 | 90,112 | 90,112 | 90,112 |
| Graph DB bytes | 581,632 | 2,109,440 | 4,014,080 | 20,553,728 | 41,680,896 |
| Embedding index vectors / bytes | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 |
| Idle RSS (kB) | 12,204 | 14,352 | 16,872 | 21,012 | 21,188 |
| Peak RSS after sync (kB, `VmHWM`) | 13,272 | 16,888 | 21,040 | 21,364 | 21,364 |
| Peak RSS after run (kB, `VmHWM`) | 13,620 | 17,064 | 21,364 | 21,364 | 21,452 |

Dictionary notes:

- `peak_rss_kb_*` fields read `/proc/self/status` `VmHWM` (kernel-tracked
  high-water mark), unlike the earlier pass which only sampled `VmRSS`.
- "Reported applied" is the `applied` counter returned by the existing
  `SyncReport`; it is a per-batch counter, not a total row count. The
  completeness evidence is `complete:true`, the final cursor and the
  relationships count.
- The 50k/100k runs are superlinear because each synthetic fact rewrite creates
  history edges; the adaptive batch size and cooperative yield keep foreground
  latency bounded. On this host 100k total time was about 16.3 minutes
  (815 s insert + 160 s sync).
- Context packet returned 0 items because the synthetic query does not match
  generated fact values. Build time is measured; content quality is not.
- "Semantic path" uses `FakeEmbedder`; it measures the store path, not a real
  embedding model. Real R1 embeddings were verified separately (896 dimensions
  over mTLS in `r1_live`).
- RSS does not include the separate `llama-server` processes used for live R1
  verification (about 571 MB and 549 MB RSS while both chat and embedding
  servers were loaded on the host).

## Memory profiles (release build, 10,000 records each)

Each row is a separate `cortex-bench --records 10000 --profile <name>` run.
Peak values are `VmHWM`. Values recorded during the 2026-12-23 pass:

| Profile | What it exercises | Peak RSS (kB) |
|---|---|---|
| `idle` | Store open, recovery, startup only | 17,280 idle RSS |
| `sync` | Insert + sync | 21,504 |
| `embeddings` | Embedding path with `FakeEmbedder` | 17,120 |
| `agent` | Agent loop without model | 16,680 |
| `model` | One R1 chat request through the real local server | 16,760 |
| `combined` | Agent + model + embeddings + sync path | 18,752 |

The model profile Cortex peak is about 16.8 MB. The real R1 `llama-server`
process is separate and was about 0.57 GB RSS for the chat server (plus about
0.55 GB for the embedding server). A phone total must include the model server
if it runs on-device.

## Earlier pass (2026-12-22) for comparison

The previous release run on the same class of host recorded 1k/5k/10k/50k/100k
insert times 0.615 / 4.394 / 9.482 / 128.776 / 582.813 s and sync times 1.186 /
3.834 / 13.394 / 80.787 / 110.170 s. The 2026-12-23 repeat is slower at 50k/100k
on this shared VM, and both kept `complete:true` with the expected relationship
counts. Both runs are host results only.

## Not benchmarked

- Physical Galaxy A10 CPU/latency/RSS, battery, thermal and 24-hour soak.
- Real on-device `llama-server` inference speed or RAM use.
- Real text embedding index build/query cost (synthetic data has no chunks).
- Dashboard UI responsiveness on phone browsers.

## Cloud-first memory measurement without llama-server (2026-12-24)

The release `cortex-bench` binary was rebuilt for this pass. All six profiles
ran with no `llama-server` process and no model endpoint configured (10,000
synthetic records, host x86_64):

| Profile | Idle RSS (KiB) | Peak RSS (KiB) | Detail |
|---|---:|---:|---|
| idle | 12,348 | 12,348 | empty runtime |
| sync | 11,376 | 16,152 | 500 applied in 9.66 s |
| embeddings | 11,728 | 12,196 | 50 fake-embedder retrievals, 0 vectors |
| agent | 10,872 | 11,280 | deterministic agent done in 0.022 s |
| model | 12,064 | 12,472 | no model configured; deterministic fallback `deterministic_after_model_failure` |
| combined | 12,204 | 14,860 | 200 applied + retrieval/context + agent in 3.60 s |

This shows the Cortex process runs in about 11–16 MiB RSS on the host without
local inference. It is **not** a Galaxy A10 measurement. Large 1k–100k graph
and sync numbers above are from the earlier pass and were not re-run.
