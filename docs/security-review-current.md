# Repository security audit, 2026-12-14

## Addendum 2026-12-15 (provider manager, embedding metadata, Google accounts, calendar flow)

Reviewed the new working-tree code; host tests only, no live providers, Google
accounts, browser penetration test or A10 result.

- Provider API keys and embedding keys live only in `gateway.db`
  (`provider_keys`). `GET /v1/providers` returns `has_key`, never the key; CLI
  key entry reads stdin with no echo and is not part of argv. Existing
  `Secret<T>` masking is intact (`Secret` now derives `Clone` for runtime
  config; Debug/Display masking unchanged).
- Google account rows store refresh/access tokens in `gateway.db` (device
  local, not in backup `TABLES`). `accounts::list_accounts` omits tokens.
  OAuth uses PKCE S256, state is 128-bit random hex, single use, expires after
  600 s and is deleted before the token request. Refresh calls are serialized
  by a process lock and check required scopes before any network call. A 400
  invalid_grant marks the account revoked. Loopback HTTP token URLs are only
  accepted under `cfg!(test)` or explicit `JARVIS_GOOGLE_TOKEN_URL` with
  `valid_endpoint`; production default is HTTPS.
- Token-bearing URL is returned to the authenticated owner only; PKCE verifier
  and auth code never appear in logs.
- New routes are in `ROUTES` with `admin` scope; local Unix-socket dispatch
  still bypasses scope checks for owner CLI. The contract test probes each
  route with bad tokens and insufficient scope.
- Calendar approvals bind account/server, title, absolute start/end, duration
  and time zone through the existing approval digest. Relative expressions
  are resolved when the task is created, not at execution. Changing the
  payload invalidates the digest and marks the task failed before any call.
  `find_free` is a read task; it creates a separate approval task. Read-back
  checks id, title, start, end and (when returned) time zone. A failed write
  remains `unknown` and is not retried.
- Backup restore: log triggers are dropped while archived rows are inserted
  and restored before commit, so archived oplog is verified verbatim; table
  coverage test fails on any new table without a backup policy.
- Remaining security gaps: no dedicated canary test for provider/OAuth routes;
  dashboard account/provider screens and remote dashboard transport are not
  updated or browser-tested; Google id_token is not verified because identity
  comes from the userinfo endpoint or owner-supplied email fallback; live MCP
  servers remain trusted-configuration input.

Reviewed 4cd5cb8 and the changes below through Stage 16. Rust references use gateway/lib.rs for crates/jarvis-gateway/src/lib.rs and likewise for other crates. Host source review and tests cover application boundaries. No phone, live provider, browser penetration test or exhaustive input fuzzing. Earlier findings remain in security-review-2026-12-14.md and security-audit.md.

## High risk fixed

**High, fixed in this review.** Cloud agents could use local preapproval for writes, destructive operations and spending. A tool result fed to the next model call could influence those operations without the owner seeing the call (gateway/cloud/agent.rs:96–124, gateway/cloud/mod.rs:321–348). Authorization now requires cloud opt-in and limits the agent to discovery and owner-classified reads at both checks (gateway/mcp/client.rs:19–43,279–298). The regression at :338–346 failed before enforcement and passed afterward. Local preapproval still works.

**Previously fixed.** Backup and restore bypassed gateway CLI hardening (gateway/bin/jarvis.rs:18–27). The storage utility opened the database directly (storage/bin/jarvis.rs:6–12). Inherited dump settings could expose decrypted snapshots, vault records and recovery credentials after a crash. Both now fail closed before opening data, using the same Linux controls as the gateway (gateway/backup.rs:255–257, gateway/cli.rs:120, storage/bin/jarvis.rs:9, core/lib.rs:77–91). The isolated restore regression at gateway/cli.rs:275–299 failed before the fix with dumpability enabled and passed afterward. It checks PR_GET_DUMPABLE and the hard core limit even when configuration fails. This does not protect against root, external processes, Android-specific crash collectors or previously saved dumps.

## 1. Vault disclosure

* No direct vault-to-log, trace or error flow found. Gateway reports fixed errors and numeric audit results (gateway/bin/jarvis.rs:21–39, gateway/telegram.rs:44–45,114–116, gateway/mcp/client.rs:258–270). Secret masks Debug and Display (core/lib.rs:24–33). **Plaintext exists** in authorized local replies, including MCP (gateway/lib.rs:498–510, gateway/mcp.rs:128,190–210). Those JSON values are printable, and a client could log or forward them to a model. Keep reveal clients trusted. No automatic model forwarding found.
* Sensitive messages use placeholders. Public insert triggers reject matching bytes, and vault writes scrub earlier matching messages (storage/lib.rs:224–233,286–292,368–376, storage/archive.rs:55–77). Oplog triggers record metadata (storage/lib.rs:105–112). Sync seals snapshots and row payloads (storage/sync.rs:94–106,166,231–240). Optional plaintext search uses selected public tables and checks serialized rows (storage/sync.rs:523–556, gateway/backup.rs:293–302). Previously uploaded public data cannot be recalled by later vault insertion.
* Prompt and provider checks cover decoded input and serialized requests (brain/lib.rs:322–354, gateway/cloud/mod.rs:221–246). Scheduled notifications check at enqueue and delivery (storage/scheduler.rs:69–76,126–130). Telegram requests local confirmation (gateway/telegram.rs:110–128). No direct plaintext vault flow found to these sinks. Exact byte matching cannot establish provenance of transformed or split data. Public speech APIs rely on caller classification (voice/lib.rs:363–402). Encrypted backups leave the device. The canary test only covers scanned files and captured logs (scripts/check.sh:24–39).

## 2. External inputs

Validation is partial. Telegram checks IDs, owner, chat and file paths (gateway/telegram.rs:53–110,185–212). HTTP caps concurrent work and body reads and parses route fields (gateway/lib.rs:284–308,366–430). MCP checks JSON-RPC shape, scopes, arguments, response sizes and secrets (gateway/mcp.rs:25–55,109–145, gateway/mcp/client.rs:46–113,200–233,249–264). External tool arguments have no universal per-tool semantic schema. Ogg/Opus marker checks delegate full decoding to bounded ffmpeg (voice/lib.rs:173–208). Time input has a 128-byte cap and grammar checks (storage/time.rs:55–78,132–161). Model JSON checks depend on the action below. None of these establishes complete rejection of malformed data.

## 3. Model authority

Router parsing and user intent checks precede dispatch (brain/router.rs:44–56, brain/lib.rs:175–232). Reader text stays data (brain/lib.rs:395–473). Free prose has no general factual validator. Tool results can influence later model calls (gateway/cloud/agent.rs:96–124). Reads may still expose data or have side effects if the owner misclassifies a server. No path found from retrieved instructions to new privileges. Voice confirmation relies on transcript input (gateway/voice.rs:16–69), which does not establish speaker identity.

## 4. Credentials

Telegram PINs use salted Argon2id with library digest verification and escalating 30–3840 second lockouts (gateway/telegram.rs:5–45). Random 32-byte bearer tokens use SHA-256 and SQLite lookup with 60 requests per minute per valid token (gateway/lib.rs:131–139,189–222). No constant-time SQL guarantee or invalid-token lockout. Dashboard vault unlocking derives a key locally from passphrase and PIN (dashboard/app/crypto.ts:5–16, vault.tsx:78–90). Offline guesses have no server lockout. Supabase bearer credentials must remain usable in memory (gateway/backup.rs:70–75).

## 5. Network limits

No universal guarantee. Cloud, Telegram, remote MCP, public voice and backup use deadlines, bounded response reads and rustls with bundled roots (gateway/cloud/http.rs:13–32,91–122, gateway/telegram.rs:185–245,392–400, gateway/mcp/client.rs:200–233,295–306, voice/lib.rs:363–385, gateway/backup.rs:53–125, gateway/Cargo.toml:24–28, voice/Cargo.toml:10–11). Request limits vary, particularly public speech. Loopback model HTTP and local Supabase use plaintext (services/clients.rs:10–39,57–146, gateway/backup.rs:57). Realtime uses socket timeouts and bounded WebSocket messages (gateway/backup.rs:420–452). Dashboard fetch has a 15-second deadline but unbounded response.json() and browser trust roots (dashboard/app/dashboard.tsx:56–70). Laptop generation uses urllib and system trust (training/gen_dataset.py:35–46).

## 6. Coding runner

No host path traversal, symlink resolution or shell dispatch found in the virtual workspace. Single-component ASCII filenames, immutable snapshots, write quotas and simulated ls/wc restrict operations (gateway/cloud/agent.rs:1–61,96–116). The separate MCP stdio launcher executes configured host programs with cleared environment (gateway/mcp/client.rs:137–163). It is outside this sandbox.

## 7. Dependencies and proof

No additions. SQLite and bundled jiff timezone data support offline storage and time parsing. Argon2, XChaCha20-Poly1305 and ring support key derivation, encryption and authentication (storage/Cargo.toml:8–16). Axum, Tokio, Hyper, ureq, rustls and tungstenite provide gateway HTTP, TLS and realtime transport (gateway/Cargo.toml:7–26). Dashboard Next/React and Noble provide UI and local cryptography (dashboard/package.json:10–18). Transformers, PEFT, Accelerate and GGUF support laptop training and export (training/requirements.txt:1–6).

The local RustSec database reported nine unsoundness warnings across 162 locked packages, all for transitive heapless 0.8.0 via faster-hex. The earlier scan identified RUSTSEC-2026-0574 through 0582. No affected collection operation identified in the hex conversion calls (gateway/backup.rs:41,217). Track upstream. Advisory coverage excludes native engines, Python and browser dependencies in this run.

## Additional boundaries and remaining risks

* **Medium** Browser search uses 30-second deadlines and browser trust with unbounded JSON reads (web/search.mjs:9–28). Row limits do not bound bytes. Laptop setup executes a TLS download without a deadline, size cap or independent signature check (scripts/setup-linux.sh:14). NDK download has both limits (scripts/setup-ndk.sh:14). Release benchmarking uses bounded local HTTP (release/bench-quant.sh:26–37).
* **Medium** Ingestion quarantines likely secrets before embedding (ingestion/ingest.py:23–32,275–282). Detection is heuristic. Protect the private review database like plaintext (lines 333–351). Phone import checks metadata, fields and existing vault values (storage/bundle.rs:20–107). Laptop PDF and image extraction depend on external Poppler and Tesseract parsers (ingestion/ingest.py:77–80). Keep those patched.
* **Trust assumptions** Root installation checks ownership and package checksums (release/install.sh:6–27). The archive must be authenticated separately and extracted into a trusted directory. Boot discards output (release/boot.sh:2–10). Confirmed private voice uses local espeak and playback (gateway/voice.rs:108–115). Neither that child process nor laptop tooling is covered by the Rust dump protections. Spoken confirmation is vulnerable to replay within earshot.
