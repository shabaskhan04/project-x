# Device checklist (deferred checks)
(Agents append items per stage. Final run order is in spec Section 20.)

## Standalone R1 on Termux · v0.1.0

- [ ] Follow the [release instructions](STANDALONE.md) in a fresh Termux home on each supported ARM architecture. Record Android version, ABI and installer checksum.
- [ ] Verify download recovery, checksum rejection and model activation. Use synthetic input to test offline inference after restart.
- [ ] Measure peak RAM, first-token latency, heat and background survival with the screen off. Check reminder delivery after reboot with Termux:Boot enabled.
- [ ] Stop the gateway and model, check both ports are released and confirm that rerunning setup preserves synthetic history.

## Added 2026-12-15 (provider manager, embedding metadata, Google accounts, calendar flow)
- [ ] Add a provider key through `jarvis providers add ... --key` with stdin on the A10; confirm the key never appears in `jarvis providers`, logs or dashboard output.
- [ ] Select each routing mode and confirm sensitive data and offline mode never choose a cloud target.
- [ ] Install a GGUF local model path and run `jarvis models test` and a real inference turn; measure load time, peak RSS, first token and generation speed. Test missing/corrupt model fallback.
- [ ] Configure an embedding provider and run incremental indexing; test interruption/resume, model switch, deletion propagation and offline fallback.
- [ ] Complete Google OAuth with PKCE against the owner's client; verify refresh rotation, revoked-account detection, scope denial and disconnect for two accounts.
- [ ] Run `jarvis task add free "Khan Designs" tomorrow`, approve the child task, and verify a single event with absolute start/end/time zone via live MCP on a disposable calendar.
- [ ] Change the approved payload or deny, and confirm no event is created. Simulate lost create response and confirm `unknown`, not a retry.
- [ ] Run the backup/restore drill against the configured Supabase project and verify restored tasks, decisions, reminders, worker offline state and cleared leases.

## Stage 00
- [ ] Run tools/probe.sh on the A10 in the intended execution context. Review the JSON for private identifiers before committing it as `docs/probe/a10-<serial>.json`. Update docs/assumptions.md for A1–A14 using actual evidence.
- [ ] Confirm ABI selection, executable paths, root and SELinux service permissions, cgroups, memory after boot, swap, CPU topology, battery and thermal readings. Test input keys, playback and capture in practice.
- [ ] Repeat with an approved HTTPS target, a cooperating LAN peer and a large non-sensitive local file. Verify sustained cold reads separately.
- [ ] Re-measure the baseline and each available §5 service on the A10. Check actual native builds and instruction compatibility before deployment.

## Stage 01
- [ ] Verify bundled SQLite on the selected A10 ABI in a private directory. Check WAL, permissions, FTS5/trigram, backup space and snapshot recovery on eMMC.
- [ ] Measure transaction latency, checkpoint stalls, actual cache use and peak RSS during writes and archive restore.
- [ ] With owner approval and disposable test data, power down mid-write using the stage brief procedure. Reopen and check SQLite integrity, foreign keys, FTS consistency and committed history. Record any recent transaction loss under synchronous=NORMAL.

## Stage 02
- [ ] Measure filtered and full dense scan and BM25 latency at 20k and 100k chunks on the A10. Record ABI, SIMD availability, model, cache state and memory.
- [ ] Repeat with the LLM resident. Record SQLite page-cache pressure, RSS and memory kills.
- [ ] Verify loopback llama.cpp embedding format, model identity, dimensions, timeout and offline fallback. Check interrupted batch resume and SIMD parity on the selected ABI.

## Stage 03 (deferred)
- [ ] Check configured timezone precedence, Android persist.sys.timezone and UTC fallback.
- [ ] With the Android sink installed, observe a real notification once and verify ordered missed notifications after reboot.
- [ ] Schedule a reminder and check firing with the screen off for eight hours. Measure suspend-related delay.
- [ ] Check forward and backward NTP corrections, including initial network time acquisition. Verify no repeats or skipped due items.

## Stage 04
- [ ] Run A2 on the owner's kernel. Identify LMK/simple-LMK, verify vmstat, swap and MemAvailable signals and pressure eviction while preserving reserve. Measure each model's peak RSS and adjust estimates.
- [ ] Read back daemon and child oom_score_adj and affinity under Magisk and SELinux. Exercise watchdog respawn after kill and hang, child cleanup, and denied privilege fallbacks.
- [ ] Measure cold and warm start latency for chat, embeddings, STT and TTS. Validate mmap without mlock, private endpoints, health checks, streaming, speech PCM and preload timing against actual builds.
- [ ] Measure maximum sustained tokens/s before thermal throttling. Verify CPU capacities, battery and temperature paths and units, charging behavior, background deferral, polling CPU and daemon RSS on the A10.

## Stage 05
- [ ] Run eval_model.py with the shipped adapter and router grammar. Record JSON validity (100%), tool accuracy (target ≥90%), argument exact match, reader grounding (≥98%), abstention precision/recall, extractor F1 and vault isolation (100%). Tune offline confidence on held-out data.
- [ ] Measure first spoken words end to end on the A10, warm and cold. Targets are ≤5 s warm and ≤12 s cold. Record and revisit budgets using measured results.

- Security audit follow-up (2026-12-14) — verify access controls for DB/WAL, snapshots, watchdog configuration and local sockets. With synthetic data only, check Android tombstone/core dump access and retention, then remeasure the patched SQLite build and vault guard latency on the A10.

## Stage 06 gateway
- [ ] In an owner-only directory check SQLite and socket modes, Android UID and SELinux access, loopback isolation, time zone fallback and restart after process death. Keep LAN disabled unless protected by an encrypted network.
- [ ] Pair a disposable real Telegram bot on mobile data and Wi-Fi. Test private-chat ownership, command replies, PIN rejection alerts, deletion of the PIN command and temporary notice with synthetic data only. Confirm no vault value crosses the network.
- [ ] Switch networks mid-poll and check TLS roots, reconnect/backoff, update replay, pending deletion and clock corrections after suspend.
- [ ] Record idle poller battery drain over eight hours against an idle baseline with comparable signal and screen state. Target small additional drain. Record RSS, Argon2id peak and latency, socket response time and installed binary size on the actual target.

## Stage 07
- [ ] Record numeric getevent -t down/repeat/up on the A10. Verify the event node, key code, su permissions, 700 ms hold, tap toggle, vibration command/sysfs and barge-in.
- [ ] Probe tinycap stdin/stdout conventions, gain, sample format and 16 kHz mono. Check silence endpoint, recording cap, Termux:API private file access and no-mic fallback.
- [ ] Measure Whisper real-time factor, governor thread count, pressure and peak RSS on available A53/A73 cores. Confirm no overlap and measure button-to-first-word latency.
- [ ] Verify FFmpeg libopus, espeak-ng, optional Piper, tinyplay stdin, Termux and cmd media against the audio HAL. Test confirmation using dummy data only. Verify paired Telegram audio with public fixtures.

## Stage 14
- [ ] Probe installed server flags, private model path, available storage and memory. Verify hashes against the trusted manifest and reject a corrupt copy.
- [ ] On the same quantised base compare LoRA loaded, disabled and merged for tokens/s, peak RAM, thermal readings and throttling through repeated router plus reader turns. Stop on resource pressure and restore the previous profile.
- [ ] Rerun held-out routing, argument and vault gates with device quantisation. Check per-request adapter scales and repeat for the merged candidate before choosing a profile.

- Security review (2026-12-14). Verify the daemon and CLI run as the directory owner, support PR_SET_DUMPABLE and zero hard core limits, and refuse startup if protection fails. Use synthetic data to check Android tombstones and external speech processes for disclosure. Check local Whisper token spacing, confidence and confirmation with a mock vault label in a private environment.

## Stage 08
- Verify TLS against the actual device clock and bundled webpki roots, including expired certificates and a wrong clock. Confirm no fallback to an insecure connection.
- Exercise both configured targets on captive portals, airplane mode and Wi-Fi/mobile handoff. Verify 204 hysteresis and one offline queue drain.
- Measure real API latency and timeout behavior over mobile data with explicit public test tasks and spend limits. Compare reservations with provider billing.
- Verify Android notification command permissions, preview privacy, tag replacement and retry after process death. Check local result retrieval when notification posting is unavailable.

## Stage 10
- [ ] Record sanitized Android 11 settings brightness and cmd media_session responses, service help and denial formats on the actual ROM. Compare every doctor probe against permissions and actual results. Replace representative fixtures with reviewed captures.
- [ ] Exercise every row in stage-10.md under daemon credentials. Verify battery, free storage, package list, route, notification replacement, vibration, flashlight ID and syntax, music limits, adaptive brightness and both undos.
- [ ] With owner present, test Wi-Fi, Bluetooth, airplane, hotspot and DND, then restore initial state. Verify screen, navigation and media keys, Settings intents, clock handlers, timer and alarm cancellation.
- [ ] Capture a non-sensitive screen in a private directory. Check PNG, mode, refusal to overwrite, memory peak and cleanup. Measure command latency and timeout behavior. Confirm failed actions never leak output.

- Security review 2026-12-14 — With synthetic data, check Android tombstones, helper crash output, logcat and notification history for plaintext. Verify the daemon's dump restrictions on device.

## Stage 09 MCP
- [ ] On the A10 verify private socket, token revocation, denied HTTP reveal and local confirmation with disposable fixtures. Connect two MCP clients concurrently and measure baseline, connected and peak daemon plus adapter RSS during pagination and calls. Record in metrics.md.
- [ ] Test a trusted native ABI-compatible stdio server, including timeout, cleanup and oversized replies. No Node or Python on the phone.
- [ ] Verify the configured HTTPS JSON MCP server and separate connectivity probe, including airplane mode refusal without contacting MCP, recovery, auth and confirmation. Record tested server revisions and RSS. See stage-09.md for the supported subset.

## Device telemetry (2026-12-16)
- [ ] Open the dashboard Telemetry page on the A10 and confirm real battery percent, charging state, battery temperature, CPU/SoC temperature, CPU usage, memory, storage, uptime and API budget values. Confirm missing kernel files show `—`, not a guessed value.
- [ ] Confirm `/v1/telemetry` over the HTTPS tunnel does not expose `android_probes` or `service_reachability` (local socket only).

## Stage 11
- [ ] Pair two A10s over home Wi-Fi and a phone hotspot. Check manual reachability, clock validity, revocation, reconnect and local fallback after Wi-Fi loss or B death. Note: the gateway chat path is not wired to the cluster yet, so this is a protocol check only.
- [ ] Verify battery and temperature paths and units, model presence and admission. Measure per-service latency and throughput locally and offloaded for chat, embed, STT, TTS and rerank.
- [ ] Record simultaneous thermal behaviour, RSS and battery drain. Keep Tier 2 disabled until benchmark approval, then check exclusive loading and recovery.

## Stage 12
- Measure mobile upload throughput, retries and data use, including disconnection mid-batch. Measure battery, peak RSS, WAL growth and resume cost for a large first sync.
- Confirm full sync runs on charging power only. Check battery status path and permissions and verify unknown status defers. Exercise process death, restart and clock skew in both directions against server scheduling and JWT expiry.
- Verify private credential injection, actual local model port and re-embedding after change, TLS, Realtime notification and polling fallback, restore time and counts on a scratch device ID. Never wipe the owner's database for a drill.

## Stage 13
- With an approved dashboard report producer and command consumer, measure online ask-to-result time including polling. Disconnect the A10, verify pending survives reload, reconnect and verify exactly one result. Check heartbeat staleness, report refresh, rejected stale edits and token expiry.
- Verify mobile layout, keyboard navigation, Argon2 memory pressure and local vault hiding on background. Check phone logs and network capture for absence of vault data using synthetic fixtures only.

- With synthetic data on LineageOS, verify gateway, backup/restore and storage CLI can disable dumps before database access. Check Android tombstones and logcat for synthetic values after a controlled crash.

### Stage 15
- On the A10, measure elapsed time, peak RSS and disk/WAL growth for a 10k bundle with the production model. Re-import and check unchanged counts, search indexes and sync. Verify interruption recovery and free-space failure.
- After private review, run the owner's 200-question own-data set with matching laptop/phone embedding settings. Check date filters, people/place matches, recall and secret exclusion. Record aggregate metrics only.

## Pre-A10 software checkpoint (2026-12-15)

Host checks passed for the software paths below. Do not tick these until the
same steps run on the Galaxy A10 with owner credentials and synthetic secrets.

- [ ] Confirm `gateway.key` is mode 0600 and that legacy plaintext provider keys and Google tokens migrate to sealed rows; confirm keys and tokens never appear in list output.
- [ ] Confirm routing modes: automatic falls back on rate/invalid/budget errors, manual never falls back, offline-only never calls cloud, and sensitive data stays local.
- [ ] Create and approve a Google write task; confirm read-back and that calendar creation deduplicates by `jarvisTaskId`.
- [ ] Create an embedding index, step it, rebuild it and delete a source chunk; confirm vector deletion and stale marking after a model change.
- [ ] Run the worker daemon on a LAN/Oracle worker, kill it during a task, and confirm fence/attempt reassignment and resource limits.
- [ ] Confirm background Supabase sync runs one at a time and records health in `/v1/backup/status`.
- [ ] Measure dashboard usage on the A10: sign-in, direct mode with no report, all 22 screens, memory and battery for the browser.

## Stage 16 release sign-off

- [ ] Work through spec §20 items 1–20 with the matching archive. Record private probe output, A1–A14 fixes, service.d startup after reboot, fallback path, upgrade, rollback, retained data and purge on a disposable install. Check Magisk, SELinux, optional Termux battery exemption and timed wake lock release on success, error and interruption.
- [ ] Measure idle RSS and MemAvailable, then cold/warm startup, throughput, peak memory and thermal throttling with identical prompts and context at 2/4/6 threads and each affinity setting. Compare Q4_K_M, Q4_0 and Q5_K_M for the same base model. Require headroom and quality gates before selecting a winner.
- [ ] Verify voice capture/playback, embeddings, import and retrieval scales, exact synthetic vault recall, router accuracy and grounding, Telegram, provider consent, local tools and every Android capability. Confirm cluster fallback and encrypted backup/restore with the dashboard.
- [ ] Run 24 hours through sleep, reboot, charger changes and network loss. Check RSS trend, bounded logs, durable jobs and exactly one delivery per reminder.

## Turn pipeline, memory and cloud queue (2026-12-17)

Host tests cover the synthetic flows below. Do not tick these until they run
on a real A10 with the owner's own data and synthetic secrets.

- [ ] Send text on button, Telegram and API. Confirm all channels create turns in the same table and show correct route, source and job badges in the dashboard. Confirm a phone restart keeps the turns.
- [ ] Capture "remember I saw Priya at Luigi's yesterday" and ask "when did I see her?" and "what is the name of that restaurant?". Confirm the answer names Priya/Luigi's with a memory source, and a missing memory says "I don't have that in memory." without a cloud request.
- [ ] Ask an ambiguous "her" or "that restaurant" after two captures. Confirm a clarification question appears.
- [ ] With cloud off, ask a general question. Confirm one queued job with the channel reply target, duplicate question reuse, cancel from dashboard, expiry after TTL, and one notification/Telegram delivery after reconnect. Repeat with a failed provider attempt and confirm no duplicate send.
- [ ] With `JARVIS_CLOUD_CONTEXT=recent`, confirm at most the last three safe user turns are sent and `context_sent` is recorded, and that commands, blocked requests and memory captures are excluded. With default settings confirm no context is sent.
- [ ] Send arbitrary voice speech on button and Telegram. Confirm voice heavy permit and governor are released before router, memory, cloud and TTS. Confirm vault/forget/admin/provider/settings speech needs local confirmation, low-confidence STT asks for confirmation or text, and Telegram voice needs device confirmation.
- [ ] Run the canary secret through turns, chunks, cloud queue, notifications, logs and dashboard. Confirm `JARVIS_CANARY_SECRET_7f3a91` never appears.
- [ ] With local embedding enabled (bge-small-en-v1.5 Q8), confirm the first start auto-activates an index, a new memory chunk is indexed by the background loop, and lexical fallback still answers when the embedder is stopped.
- [ ] Measure gateway RSS (estimate 25-50 MB), embedder RSS (60-90 MB), Whisper transient (120-160 MB) and espeak transient (10-20 MB). Confirm R1 registration uses required_mb 700 and the governor refuses when memory is short.
- [ ] Confirm the dashboard Conversations, Memory chunks, Queue, Voice and Workers/Nodes views show real gateway data or an empty state, and that only owner requests pass the direct allowlist.

## Instant local commands (2026-12-18)

Host tests cover parsing, fixed root lines and brain rule routing with fakes.
Do not tick these until they run on the real rooted A10.

- [ ] With Magisk root granted, send `time`, `volume 40%`, `volume up`, `volume down`, `brightness 50%`, `brightness up`, `torch on`, `torch off`, `media pause`, `media play`, `media next`, `media previous`, `set timer for 2 minutes` and `open settings` through local chat. Confirm each reply appears in under a second and the phone state changes. Measure the time from send to reply.
- [ ] Run `open whatsapp` and one app name that is not installed, and one name that matches more than one package. Confirm the installed app opens, the missing app replies "I don't have that app.", and no package runs for a rejected name.
- [ ] Confirm root is not prompted repeatedly, `su -c` works for `cmd`, `settings`, `am`, `input`, `monkey`, and a missing `su` returns "Unavailable on this device." without crashing the gateway.
- [ ] Confirm Telegram owner text also runs instant rules, while MCP `ask` cannot run them, and fetched or tool text never triggers them.
- [ ] Confirm `jarvis device volume 40%` still asks for confirmation within 30 seconds and undo still works.

## X Cortex — Device B and dual-device (2026-12-22)

Not done in this session; do not tick until the gateway and dashboard wiring
land and the binaries are built for Android. Full list in
`docs/cortex/HARDWARE_CHECKLIST.md`.

- [ ] Build `cortexd` for aarch64 (and armv7 if needed) with bundled SQLite; install with `scripts/cortex-android-install.sh`; confirm mode 700 directory and mode 600 identity files.
- [ ] Pair Device A and Device B with the existing Stage 11 mTLS routine; `cortexd nodes test` passes over Wi-Fi and over private Tailscale; fails closed with networking off; a revoked peer is rejected.
- [ ] Save, correct and delete facts on Device A; confirm sync, history, tombstones and graph cleanup on Device B, and that a corrected fact on A overrides a stale graph value after reconnect.
- [ ] Stop Device B; confirm Device A chat, local memory, reminders and rules still work. Start Device B; confirm incremental sync resumes without duplicates.
- [ ] Confirm a `JARVIS_CANARY_SECRET_7f3a91` vault value never appears in `graph.db`, `cortex.db`, logs, peer frames or packets.
- [ ] Run `cortex-bench --records 1000 --records 10000 --records 50000 --records 100000` on the phone; record idle/peak RSS, latency, 24 h survival, battery %/h and battery temperature.

## X Cortex second-pass integration deferred checks (2026-12-22)

- [ ] Install the Android NDK and cross-compile `cortexd` for aarch64 and armv7; record the exact command and binary ELF check. (Blocked in this VM: no NDK.)
- [ ] On Device B, run `scripts/cortex-android-install.sh` and confirm mode 700 prefix, mode 600 identity/config, and Magisk boot service starts `cortexd extension` after reboot.
- [ ] On Device A, start the gateway with `CORTEX_PEER_ADDR`, `JARVIS_CORTEX_DIR` and `JARVIS_CORTEX_SYNC_SECONDS`; check `/v1/cortex/status` is `live`, then stop Device B and confirm chat still answers locally without a long delay, and the circuit breaker reports open.
- [ ] Use the dashboard Cortex pages on a real browser against the gateway: overview, graph zoom/pan/search/expand/evidence, agent run and cancel, workflow save/dry-run/run/history/approve/reject, proactive save and tick. (Browser interaction not run in this VM.)
- [ ] Confirm automatic sync: save a fact/correction/deletion on Device A, wait one sync interval, verify Device B graph and the chat graph answer, then disconnect and reconnect to verify catch-up.
- [ ] Confirm `JARVIS_CORTEX_AGENT_CONFIRM=1` with a configured Device A provider runs a planning/research agent through chat and returns a real result; without the opt-in or provider, confirm the honest capability error.
- [ ] Enable a proactive category, pair a Telegram owner, let a tick run, and confirm the suggestion appears in `GET /v1/notifications`, in the dashboard inbox and in Telegram exactly once; acknowledge it and confirm it leaves the pending list. Repeat with no owner paired and confirm it stays inbox-only.
- [ ] Measure 100,000-record sync on Device B (the host run now completes with `complete:true`; phone timing is still unmeasured).

## X Cortex production readiness checks (2026-12-22, all unverified on device)

Host evidence for each item is in `docs/cortex/RELEASE_READINESS.md` and
`docs/cortex/INTELLIGENCE_EVALUATION.md`. Do not tick until observed on the phone.

- [ ] Confirm the CI workflow `release-candidates` produced the Android artifact (or a local NDK r26d build succeeded); record the command/artifact hash.
- [ ] On Device B with `cortexd` running, confirm all eight agents answer through ordinary chat or `/v1/cortex/agent/run`: memory/planning/productivity/reflection/monitoring complete deterministically, knowledge_graph/workflow use Device B, research returns sourced results or an honest provider error.
- [ ] Configure a real local model endpoint (`CORTEX_MODEL_ENDPOINT`) on Device B and confirm one model step uses it; then remove it and confirm the honest capability error returns.
- [ ] Enable peer inference/embedding from Device A (`/v1/cortex/peer`), confirm Device B uses it, check the daily token quota and cancellation, and confirm vault text is refused. Confirm both stay off by default.
- [ ] Set routing mode `free_only` and confirm a paid provider is never selected; set it back.
- [ ] Confirm the dashboard notification inbox and other Cortex pages in a real browser on the LAN/Tailscale address; acknowledge a notification from the dashboard and confirm the Android client reads `/v1/notifications` and clears it with `/v1/notifications/ack`.
- [ ] Confirm a normal command and local chat answer promptly while a slow model request/agent run is in progress (no gateway-wide blocking).
- [ ] Measure 24-hour survival with proactive enabled; record battery %/h and battery temperature.

## Cloud-first verification (2026-12-24; all deferred, needs device/credentials)

- [ ] Install lightweight Primary + Cortex archives on both devices with **no** R1 add-on and no GGUF; confirm both start, pair over mTLS and answer memory/reminder/calculation/keyword commands offline.
- [ ] Confirm Primary archive has no `llama-server`/`llama-embedding`/`profiles`, no llama-server process starts on boot, and Device B stores no provider key.
- [ ] Add a real cloud provider on Device A (`jarvis providers`/dashboard), mark `cost: free` only after checking entitlement, run `jarvis providers test`, and verify a simple question, tool call and agent decision use that provider.
- [ ] Verify automatic provider selection and manual role assignment, per-agent model preferences (reasoning/tools/conversation roles), provider switching, and fallback when one provider returns 429 or is disabled.
- [ ] Verify `free_only` skips providers marked unknown/paid; verify explicit paid provider is never chosen by `automatic` (use usage/log inspection, not only reply text).
- [ ] Disconnect network or disable all providers; confirm deterministic replies work and AI tasks are queued (not marked complete), then reconnect and confirm eligible queued tasks resume; test expiry, cancel, duplicate question and reconfirmation (`JARVIS_CLOUD_POLICY=ask`).
- [ ] Stop Device B; confirm Device A rules, memory, reminders and normal chat still work and status shows peer offline; restart Device B and confirm sync resumes.
- [ ] Verify vault canary never appears in cloud requests/logs/queue and that provider switch keeps memory, graph, preferences, tasks and agent configs.
- [ ] Test local embeddings (optional add-on or endpoint), authorized cloud embeddings, and keyword-only fallback independently from chat provider.
- [ ] Measure gateway + cortexd RSS on the A10 with no llama-server and confirm 2 GB phone stability; measure download/install size of Primary and optional add-on.
- [ ] Run live cloud evaluation with authorized credentials; record results separately from fixture/mock tests.
