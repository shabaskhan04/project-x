# QUESTIONS
(Agents add ambiguities here with the chosen safe default.)

## Enforced setup · 2026-12-18

- `xcore.sh setup` now asks for every required service and enables what the script can: cloud, Telegram, dashboard, backup/sync and relay credentials, embedding endpoint and index, voice, MCP config, Google OAuth client, LAN address, laptop tool check, morning brief and dashboard preview.
- Missing required services do not block offline use. Setup names them at the end and asks the user to press Enter to continue offline (interactive only). Non-interactive runs exit successfully.
- Setup runs `jarvis nodes` after start. It reports the second A10 as paired only when at least one node is listed, and notes that chat work is not routed to it. With no node listed, setup reports it missing.
- Setup runs `jarvis mcp list` for each usable enabled MCP server (approved tool plus an `https://` URL with probe or an absolute executable command) and reports MCP tools as on only when every usable server answers with a tool list and no error.
- Google OAuth still needs the owner's browser consent. Setup saves the client ID and secret, then runs `jarvis google accounts`. It reports accounts connected only when an active (not revoked) account has refresh access (`has_refresh: true`); otherwise it reports Google OAuth as missing until authorization completes and a token is stored.
- Setup runs `jarvis cloud on` when a Groq key is saved. If the switch fails, it reports cloud as missing.
- The local embedding server uses `llama-server --embedding` with the supplied GGUF path on a saved loopback port. A supplied external loopback URL skips the local process. The embedder PID and log live in the private data directory and stop with `xcore stop`.

## Setup classification · 2026-12-18

- Owner decision: cloud, embeddings, dashboard, Telegram, voice, MCP tools and morning brief, Google accounts and OAuth, Supabase backup and sync, encrypted relay, LAN HTTP access, laptop tools and the second A10 are required in the full setup.
- Cloud setup is required, but offline rules, memory, reminders and the cloud queue keep working without network. Setup prompts still let the user press Enter to stay offline and add the service later with `xcore setup`.
- A local chat model (R1/Qwen) is optional and not needed. The Linux coding worker is optional and can be set up later.
- The second A10 is required in the plan, but its pairing remains host-tested only and is not wired into chat. Docs keep that limitation explicit.
- The current code starts cloud off (`never`), voice off, and the morning brief paused. Docs mark them required and tell the owner to enable them during setup. No runtime default was changed in this docs pass.

## Stage 00
- How can §5 be measured before the services exist? Keep estimates separate from actual no-op RSS. Measure each real workload when available and repeat on hardware.
- Which network targets and LAN peer are authorized? Default to no traffic. Accept an explicit HTTPS URL and defer A14 until a cooperating peer exists.
- Which TTS backend? Use §5 baseline espeak-ng. Native source trees are caller supplied.

## Stage 01
- Does portable JSON include secrets? Exclude vault and derived indexes, audit and sync state. Use a private SQLite snapshot for full recovery. Purge explicitly clears vault too.
- What goes into oplog before encrypted sync exists? Record only operation, time, table and ID. Retain audit across purge.
- How should ambiguous aliases and forget work? Reject collisions, use exact normalised names, delete whole fact chains and scrub matching messages. Never search messages by secret bytes.

## Stage 02
- Can a strong fuzzy score or fragment authorize disclosure? No. Only a unique normalized name can reveal. Rank label suggestions above a threshold and require exact selection. Telegram requires verified PIN and scheduled deletion within 60 seconds.
- How to score LoCoMo? Use one dialogue turn per chunk, macro mean fraction of annotated evidence IDs retrieved at six before abstention, excluding empty evidence and adversarial questions. Use the deterministic fake for reproducible CI. Reader accuracy remains separate.
- Which time and entropy conventions? UTC ISO dates, inclusive ranges and UTC relative days. Use Shannon entropy ≥3.5 bits per character. Disable query embedding for code-bearing input.

## Stage 03
- Which local time and cron conventions apply? Use 09:00 for dates without times, strictly upcoming weekdays for “next”, five numeric fields with Sunday 0/7 and traditional day OR. Skip nonexistent cron minutes, reject nonexistent explicit dates and use only the earlier repeated minute.
- What survives a delivery crash? Commit occurrence and channel keys together. Retry with the same key until acknowledged. External exactly-once effects require sink deduplication. Select Telegram only when online at firing, keep retries durable. Replay overdue occurrences in order.

## Stage 04
- How long should hints and retries last? Use 5 s unused, 10 s readiness, exponential 1–32 s restart delays and one replay for idempotent requests before any output.
- Which pressure and thermal thresholds? Treat new allocation stalls or scanning with exhausted swap as pressure. Defer background work on unknown battery/temperature or above 40 C battery temperature. Treat every model as heavy and serialize requests.
- Which engine APIs? Use private loopback HTTP or Unix HTTP, GET readiness, llama.cpp JSON and SSE, and local speech wrappers with raw PCM. No offload or automatic cloud fallback. Reject on missing memory data.

## Stage 05
- What authorizes router writes or voice actions? Only direct trusted commands authorize changes. Routed writes must match explicit alternate forms verbatim. Vault and policy commands stay deterministic and local. Reject untrusted transcripts.
- No cloud redaction policy, confidence calibration or live adapters yet. Default cloud off per session, require online and synthesis flags, redact identifiers conservatively, use scripted transport only. Start at mean log probability -1 pending tuning. Queue ordinary offline questions locally. Log metadata with both bodies redacted.
- Which grammar and locale? English commands, ISO birthdays, caller-supplied IANA zone, explicit separators. Reserve later-stage controls with an unavailable response.

## Stage 06
- Telegram reveal conflicts with the absolute ban on sending vault bytes to cloud APIs or messages. Use a temporary notice after Argon2id verification, with a short-lived exact-label grant redeemable only on the private Unix socket. Set PIN locally during pairing. Require explicit confirmation for every reveal, including phrases. No remote value transport.
- Section 13 leaves DTOs, limits, CLI syntax and stage dependencies open. See stage-06.md. Prefer owner-only operations, explicit unavailability for absent backends and conservative chat permissions. No automatic LAN exposure. Treat the Stage 06 brief as the implementation boundary for later CLI and MCP features.

## Stage 07
- Which cloud provider and what consent? Default local only. Offer explicit public-only HTTPS speech endpoints. Never send unclassified microphone or Telegram audio, private replies or tier-0 content.
- Can transcripts authorize changes? Restrict ordinary speech to read-only rules. Require a fresh local spoken challenge for destructive rules and exact vault playback, deny both remotely. Treat missing confidence as low.
- No A10 trace supplied. Use representative numeric getevent records pending owner capture. Use FFmpeg with libopus as a bounded external codec to avoid linking multimedia libraries into the daemon.

## Stage 14
- What may leave the laptop? Only generated synthetic examples. Optional API variation receives fixed English template stems only. Exclude vault writes and use label-only probes for cloud safety.
- What qualifies a CPU smoke run? Verify conversion and real routing separately from quality. Keep smoke metrics ineligible for release. Use the existing system prompts as task tags for multi, preserving Stage 5 inputs.
- How strict is reader support? Require an exact span from the cited block for the offline metric, stricter than the Stage 5 lexical guard. Score an empty answer denominator as zero.

## Stage 08
- Section 8.4 describes vault lookup. Keep that local. Use the Stage 8 brief and §14 for escalation. Cloud defaults off, ask requires per-job owner approval, and only public tasks qualify.
- Exactly-once remote push cannot be inferred after lost acknowledgements. Commit one keyed local notification with the result and require the notification sink to replace by key. Surface ambiguous sends as unknown.
- No shell or filesystem layout specified. Use isolated virtual directories with immutable optional public snapshot files and built-in commands only. Reserve conservative token and configured maximum cost per attempt in UTC.

## Stage 10
Which actions, privileges and notification contents are safe across ROMs? Use fixed settings intents and generic reminders. Only the Unix owner can execute. Require a fresh matching confirmation for Wi-Fi, torch and key events. Use direct Android binaries under existing permissions, never request su. Doctor reports help/read probes separately from actual device verification. Limit undo to readable settings.
Treat settings writes, media, screen, radios, clock intents and screenshots as confirmation-required. Use a fixed create-only private PNG in the daemon directory. No firmware transcripts were supplied, so host fixtures are illustrative and actual Android 11 recordings remain deferred.

## Stage 09
Section 14 does not specify MCP versions, transport options or confirmation UI. Use stateless Streamable HTTP JSON responses (no SSE subscription), synchronous atomic calls with best-effort cancellation, and bearer authentication even over stdio. Use the offline pack only for emergency_lookup. Require an explicit local owner confirmation for each non-read external call unless pre-approved. Cloud agents cannot supply confirmation. Default to disabled and offline. Never hand vault_get to the model bridge.

## Stage 11
- How to bootstrap trust? Use manual addresses and owner-verified SHA-256 fingerprints of exchanged self-signed DER certificates, plus a single-use random code valid for five minutes. Removal is local on each node.
- What may travel? Only explicitly public inference on opted-in services. Unknown health on B blocks offload. Tier 2 requires a separately configured benchmark-approved model and explicit hard offline routing. No backup promotion before Stage 12.

## Stage 12
- How to replay ID-only triggers and include untracked tables? Use consistent logical checkpoints with encrypted content-addressed blocks. Incremental commits reference unchanged blocks and authenticate the oplog range. Publish the checkpoint last. Only one primary per device ID.
- Does opting out permit plaintext vault backup? Never. Limit plaintext to explicitly selected public search data, guarded against vault matches. Keep recovery material and command signing separate.
- The brief lists sample remote commands without owner confirmation or result-disclosure rules. Only status and snapshot requests are enabled. No arbitrary text, vault, tool, or side-effect command is executed.
- The crypto algorithms are unavailable in standard WebCrypto. Use pinned local Noble modules for browser interoperability. No remote scripts.
- The CLI is invoked explicitly or by an owner scheduler. Weekly eligibility uses server time on sync. No background network connection when sync is off.

## Stage 13
How should richer dashboard commands and views work with the status/snapshot-only worker and API reveal denied? Use a separate owner-scoped encrypted inbox and encrypted device report with a fake producer for acceptance. Edits are requests until the device republishes. Require an offline, separately provisioned encrypted vault file with per-label passphrase plus PIN protection. Never transmit its contents. Leave optional direct mode disabled.

- Stage 14 training coverage — How should six semantic categories map to the narrower Rust extractor? Keep them in family metadata. Follow the Rust candidate validator for text/date and the exported prompt for NOT_FOUND. Leave runtime key admission unchanged.

- Stage 14 exam — The requested dev-only exam cannot satisfy the manifest writer's final test requirement. Leave that check intact and label the printed command as conditional on a separate approved final test. The tracked runbook is docs/training-runbook.md.

### Stage 15
- No wire format, confidence policy or window thresholds specified. Use versioned SQLite with ordered SHA-256, explicit owner decisions in a separate private laptop database, no automatic fact or vault writes. Use 30 minutes or eight turns, next weekday strictly later, no guessed date without an anchor. Hash integrity assumes trusted owner transfer.

## Stage 16
- Section 5 specifies idle RSS only. Until a separate binary ceiling is agreed, gate both at 25,000,000 bytes.
- No approved model hashes or A10 timings are supplied. Require an operator-pinned SHA-256, stay offline by default and retain Q4_K_M pending paired measurements.
- No soak slope threshold is given. Allow at most 1 MiB fitted growth after warmup and enforce the absolute idle limit separately.

## Turn pipeline, memory and cloud queue (2026-12-17)

- **Cloud queue default:** queue only when cloud is configured, policy is not `never`, and `JARVIS_CLOUD_QUEUE` is not off. This avoids dead jobs on unconfigured installs. Personal recall misses stay local unless `JARVIS_CLOUD_PERSONAL=queue` is set.
- **Cloud context default:** none. `JARVIS_CLOUD_CONTEXT=recent` sends at most the last 3 safe user turns for general questions and records `context_sent`.
- **Failed cloud attempt:** an attempted provider failure is reported and not queued again, so a paid request is not duplicated.
- **Compute cluster:** `jarvisd cluster` remains separate and is not wired into chat offload. Dashboard Workers/Nodes shows visibility only.
- **Standalone setup:** the R1 installer remains R1-focused and now registers `required_mb=700`. Optional embedding/voice prompts were not added to that installer; docs describe the defaults and prerequisites.

## Cortex (2026-12-22)

- **Reserve sizing:** the request names 350 MiB for Cortex while the existing model governor uses 150 MiB. Keep the old default for existing model admission and use 350 MiB for Cortex budgets; both are configurable and must be tuned from A10 measurements.
- **Gateway integration:** the request expects chat to use Cortex, but automatic offload changes existing chat behavior. Left unwired in this session; the intended next step is an optional peer client with local fallback. Record the owner's preferred default (opt-in or automatic) before enabling it.
- **Cloud-authorized context:** canonical facts/records stay local-only for cloud unless the caller passes explicit `cloud_authorized`; graph records pass only if their privacy class is `public`/`internal`.
- **Proactive schedule timezone:** workflow daily schedules run in UTC until a device time zone policy is chosen.
- **Deletion scope:** deleting a canonical fact removes derived graph edges and decisions tied to its source id; canonical history outside the feed is unchanged.
