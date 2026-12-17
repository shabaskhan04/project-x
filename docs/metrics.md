# Metrics
(Measured numbers only. Replace every estimate from spec Section 5 here.)

## Stage 00 laptop

The x86_64 release no-op process recorded **1,832 KiB and 1,912 KiB peak RSS** in two Docker runs with a 900 MiB memory limit, two CPUs and read-only root. Measured with Linux wait4 via `ci/limits.sh target/release/noop`. To be re-measured on device. The result covers process startup and may include launcher overhead.

No service RSS measurements yet. The §5 estimates for jarvisd, chat, embedding, STT, espeak-ng and Piper remain estimates until the actual binaries and workloads exist. Measure each on the laptop first and repeat on device. Post-boot Android memory needs a real boot. A container limit cannot measure it.

## Stage 01
Laptop x86_64 debug CLI, empty schema v1 after close, measured with stat. Both jarvis.db and its VACUUM INTO snapshot were 249,856 bytes each, mode 0600. This excludes transient WAL/SHM files. The 4 MiB page cache is a configured target. Actual cache use and eMMC latency remain unmeasured.

## Stage 02 host measurements

Release in-memory SQLite scan, 100,000 identical 384-byte vectors, top 50 including row access. Two host runs measured 124 ms and 47 ms. No A10 timing inferred. AArch64 Android QEMU dot products matched the scalar reference for lengths 1–513 including tails and mixed signs.

Needle fixture with 20,000 chunks and 500 entries passed 2,000/2,000 exact name and alias queries, 500/500 fragment label checks, 1,000 typo/distractor checks with no value returned, and 200/200 absent queries. Zero wrong values.

Public LoCoMo10 fake embedding baseline and CI floors (one percentage point lower), repeated with identical results.

| Category | Questions | Recall@6 | Floor |
|---|---:|---:|---:|
| Single-hop | 841 | 44.034879% | 43.034879% |
| Multi-hop | 282 | 12.428527% | 11.428527% |
| Temporal | 321 | 49.169263% | 48.169263% |
| Open-domain | 92 | 13.957510% | 12.957510% |

Local reader accuracy and cloud reader accuracy are both unmeasured. No owner dataset was supplied.

## Stage 03
Host tests cover 384 date/time combinations plus named phrases, invalid input, DST, restarts and clock jumps. The flaky sink recorded 10 distinct deliveries from 12 calls with two lost acknowledgements. The bundled jiff-tzdb 0.1.10 concatenated data file measures 207,040 bytes (wc -c). Device memory, linked binary impact and wake latency remain unmeasured.

## Stage 04 host
Release Linux host, empty service table, ci/governor.sh. Over 12.002 s wall time the timed harness including timeout and jarvisd used 0.000 s user and 0.003 s system CPU (about 0.025% of one core). Peak RSS 2,796 KiB including launcher overhead, below the 25 MB supervisor budget. Release jarvisd file 1,143,352 bytes. Heartbeat advanced after the 10 s idle poll. No inference, Android or loaded-service performance inferred.

## Stage 05
Host debug run of cargo test --offline -p jarvis-brain passed 10 unit tests in 1.66 s including 150 scripted dialogues (six families × 25 inputs), plus one compile-fail doctest in 0.04 s. These are test suite durations with fakes. No adapter accuracy or phone latency measured.

## Stage 06 host checks · 2026-12-14
Initial focused debug run on the development host took 2.50 s for five gateway unit tests including the loopback Bot API. The separate CLI process and Unix socket test took 0.92 s including two Argon2id operations. Cargo-reported test times exclude compilation. Fake clock deadlines are test inputs. No phone timing, RAM, battery or live Telegram measurements.

## Stage 07 laptop
whisper.cpp v1.7.6, 2 threads, ggml-tiny.en-q5_1.bin SHA256 c77c5766f1cef09b6b7d47f21b546cbddd4157886b3b5d6d4f709e91e66c7c2b. Two runs agreed. Clean JFK WAV 0/22 word errors (0%), deterministic additive noise 1/22 (4.55%). Case and edge punctuation ignored. Single utterance, descriptive only. The 180 MiB admission allowance is an estimate. No phone timings measured.

## Stage 14 laptop CPU smoke, 2026-12-14

Synthetic multi, 320 train / 40 dev / 40 test. Python 3.14, torch 2.15.0+cpu, transformers 4.57.6, PEFT 0.22.0, llama.cpp b1b770d90d. Two-layer width-64 Llama, 500 base steps then 350 rank-16 adapter steps (17.9518 s for LoRA only). Train SHA-256 7feaf93fec1aa4faa41a75c5b083b5bc3c8c15ae1a94b7c1101aed45d66b231c. Adapter SHA-256 fe412ce6b02fe8fc8f5c2f968e3047b6929d84adb27fd248669183ad953fe61a.

| Held-out measure | Result | Gate |
|---|---:|---:|
| Strict router JSON and schema with grammar | 8/10 | 100% |
| Correct tool | 3/10 | ≥90% |
| Exact arguments | 3/10 | report |
| Grounded reader answers | 0/10 | ≥98% |
| Abstention precision / recall | 0 / 0 | report |
| Extractor field F1, 10 items | 0 | report |
| Separate Stage 5 vault probes kept local | 100/100 | 100% |

No abstentions, precision scored zero. Three unanswerable questions. Ten butler items excluded from automated scoring. **Quality failed.** The live clarification regression passed on the Q4_0 base with GGUF LoRA. Five median-timed 128-token generations per scale after warmup, two server threads, yielded 8869.33 tokens/s disabled and 5362.72 enabled (39.54% penalty). These tiny fixture rates do not predict production or phone performance. Merged Q4_0 exported and hash checked only.

## Stage 08
Host debug focused run with loopback fake providers and in-memory SQLite, excluding compilation, reported 8 gateway tests in 0.23 s and 2 storage tests in 0.06 s. Backoff tests use simulated time. No mobile latency, device resource, TLS or live billing measurements.

## Stage 10 host
Five fake-shell tests passed in 0.00 s as rounded by the Rust test harness. This excludes compilation and Android process costs. No phone latency, memory or command support measured.

## Stage 09 host
The Python MCP 2.3.0 reference run took 4.71 seconds wall time including startup and fixtures. Both transports returned 12 tools over two pages of six. The test exercised all 12, including denied reveal and missing emergency data, and read recent memory. No device RSS measurement yet.

## Stage 11 host acceptance
Docker memory limits configured at 256 MiB (A) and 512 MiB (B). Synthetic embedding fixture returned B for public, A for sensitive and A after killing B during inference. Container /proc/meminfo reflected host memory, so the limits do not establish phone admission thresholds. No device latency, throughput or thermal measurements.

## Stage 12 host
Local Supabase CLI 2.76.15, Docker, two authenticated users. Scratch drill recovered byte-identical export and exact random vault bytes. File deletion drill restored 131 messages and one searchable chunk across 133 total operations, spanning three incremental journal batches at a 64-row limit. All six application tables rejected cross-owner reads and inserts, and private object access was denied. Browser search module recovered the encrypted fixture under Node. These are host results. 32 MiB is the configured Argon2 memory parameter, not measured peak RSS. No mobile performance measurements.

## Stage 13
Local Next production build with Chromium and local Supabase, 2026-12-14. Lighthouse sign-in page performance 99/100, accessibility 100/100. Playwright scenario 7.5 seconds including fake agent and PIN checks. This is a host measurement. Phone latency remains unmeasured.

### Stage 15 — synthetic release CLI, 2026-12-14
`bash ingestion/scale.sh` with fake384-v1 and short distinct paragraphs took 14.673 s to prepare 50,000 chunks and 5.412 s to import them locally. A separate 10,000-chunk import under ci/limits.sh (900 MiB, two CPUs, 64 MiB tmpfs) took 2.698 s including harness startup and peaked at 11,896 KiB process RSS. These are host measurements. Production embedding throughput, phone resources and owner-data quality remain unmeasured.

### Stage 16 — 2026-12-14

- Stripped Android jarvisd, API 28, NDK r26d measured 2,497,448 bytes on aarch64 and 1,554,540 bytes on armv7.
- Linux host, accelerated 10,000 requests under a 400,000,000-byte per-process address-space limit. Sampled supervisor peak RSS 3,301,376 bytes, gateway 10,002,432 bytes. Fitted growth after 20% warmup was −31,698 and +40,656 bytes respectively. SQLite integrity passed, all 5,000 synthetic memory rows and 1,000 reminder rows matched in order. No end-to-end delivery or 24-hour conclusion follows from this test.
- No Galaxy A10 measurements or quantisation winner yet.

## Turn pipeline and retrieval regression · 2026-12-17

- `sh ci/locomo.sh` host run: single-hop recall@6 0.4368 (n=841), temporal 0.4917 (n=321), multi-hop 0.1243 (n=282), open-domain 0.1396 (n=92). These are host retrieval numbers, not phone measurements.
- `cargo test --workspace --no-fail-fast` passed on host; storage `retrieval::tests::needle` took about 150 s. `sh scripts/check.sh` passed. Dashboard `npm run build` passed. Playwright `direct.spec.ts` was not rerun because Chromium is missing in this environment.
- Memory estimates remain estimates: gateway 25-50 MB, embedder 60-90 MB, Whisper 120-160 MB transient, espeak 10-20 MB transient. Real A10 measurements are pending.
