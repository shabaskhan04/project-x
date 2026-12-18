# How Jarvis-Core works

The phone is the primary computer. A long-running program called the gateway accepts requests and checks what each caller may do. Required in the full setup: cloud, embeddings, dashboard, Telegram, voice, MCP tools and morning brief, Google accounts, Supabase backup and sync, encrypted relay, LAN access, laptop tools and the second A10. Optional: a local chat model (not needed) and the Linux coding worker (can be set up later). The brain applies rules to the request. SQLite holds the records, so a saved fact can be read even when the network and model services are unavailable.

## What connects to what

Solid lines show the basic local setup. Dotted lines show separately configured paths. Arrows follow the request or data transfer. Replies generally return through the same channel.

```mermaid
flowchart TD
  CLI[Owner CLI] -->|jarvis.sock| G[Gateway on phone A]
  Client[HTTP client] -->|Loopback port 8765| G
  LAN[Private LAN client] -.->|Restricted HTTP| G
  Bot[Telegram text or voice] -.->|Owner checks| G
  Mic[Button and microphone] -.-> STT[Local transcription] -.-> G
  MCP[MCP client] -.->|stdio bridge or HTTP| G
  G --> State[(gateway.db / access and retries)]
  G --> Brain[Rules and retrieval]
  Brain --> DB[(jarvis.db / records, vault and jobs)]
  G -.-> Android[Android actions]
  G -.-> Tools[Approved external MCP tools]
  G -.-> Speech[Local speech output]
  DB -.->|Eligible jobs| Worker[Cloud worker]
  Worker -.-> Provider[Configured provider]
  Worker -.->|Discovery and approved reads| Tools
  Laptop[Laptop import bundle] -.-> Import[Storage importer] -.-> DB
  DB -.-> Sync[Sync and snapshot CLI]
  Sync -.-> Remote[Supabase]
  Remote -.-> Dash[Owner dashboard]
  Remote -.-> Restore[Restore CLI] -.-> Fresh[(Fresh database)]
```

The dashboard reads device, heartbeat and snapshot metadata. Its extra reports and mailbox need a separate producer. The backup worker cannot answer dashboard commands. See [dashboard setup](stage-13.md).

## How a question gets an answer

```mermaid
flowchart TD
  Ask[Incoming request] --> Check{Channel permitted?}
  Check -->|No| Stop[Deny]
  Check -->|Yes| Secret{Contains vault value or token?}
  Secret -->|Yes| Block[Reply I don't have that and redact turn]
  Secret -->|No| Resolve[Resolve recent person or place reference]
  Resolve -->|Ambiguous| Clarify[Ask which person or place]
  Resolve -->|Clear| Kind{Request type}
  Kind -->|Exact fact| Find{Exact match?}
  Find -->|Yes| Copy[Return stored fact]
  Find -->|No| Missing[Report missing]
  Kind -->|Vault| Access{Authorized reveal path?}
  Access -->|No| Stop
  Access -->|Yes| Label{Exact label?}
  Label -->|No| Missing
  Label -->|Yes| Reveal[Copy value directly to protected output]
  Kind -->|Personal recall| Recall{Memory match?}
  Recall -->|Yes| Source[Answer with source memory number]
  Recall -->|No| LocalMiss[Say I don't have that in memory; no cloud by default]
  Kind -->|General question| Local{Local answer available?}
  Local -->|Yes| Reply[Return answer]
  Local -->|No| Preflight{Cloud configured and policy allows?}
  Preflight -->|Ready| Send[Send screened question; context only if JARVIS_CLOUD_CONTEXT=recent]
  Preflight -->|Offline or disabled| Queue{Queue enabled and allowed?}
  Queue -->|Yes| Job[Create or reuse one queued job with reply target and TTL]
  Queue -->|No| Offline[Report unavailable; no provider request]
  Send -->|Answered| Reply
  Send -->|Failed| Failed[Report failure; do not queue duplicate]
```

For example, a Telegram vault request can grant a short window to retrieve the value locally. The bot never sends the value. Ordinary chat rejects vault replies. See [gateway authentication](stage-06.md) and [cloud policy](stage-08.md).

## Shared turn pipeline

Every text channel uses the same gateway pipeline. The gateway checks the input, resolves recent references, calls the brain, records the user and assistant turns, and decides whether a cloud answer or queue job is allowed.

```mermaid
flowchart LR
  Button[Button] --> Turn[answer_turn]
  Telegram[Telegram text or voice] --> Turn
  API[HTTP API] --> Turn
  Turn --> Brain[Brain rules, memory and retrieval]
  Brain --> Turns[(turns table)]
  Turn --> Cloud{Cloud ready?}
  Cloud -->|Yes| Answer[Answer and record route cloud]
  Cloud -->|No| Queue[(jobs queue)]
  Turn --> Reply[Reply to channel]
```

- Migration 015 adds `turns`, cloud queue fields on `jobs`, and chunk provenance fields.
- A turn stores channel, role, text, route, job id, reply target, memory ids, latency and safe metadata. Vault values and token patterns are stored as `[redacted]`.
- The brain no longer queues cloud jobs itself. The gateway owns job id, TTL, dedupe and reply target.

## Memory capture and personal recall

```mermaid
flowchart TD
  Say[User says remember I saw Priya at Luigi's yesterday] --> Capture[Extract text, people, place, tags, time]
  Capture --> Chunk[(chunks with metadata)]
  Ask[User asks when did I see her] --> Resolve[Resolve her to Priya from recent turns]
  Resolve --> Search[Search text and metadata]
  Search -->|Match| Answer[You saw Priya at Luigi's on date. Source: memory #1.]
  Search -->|No match| Miss[I don't have that in memory.]
  Ask2[User asks about that restaurant] --> Place[Resolve place from recent turns]
  Place -->|One candidate| Search
  Place -->|Two or more| Which[Ask which place]
```

Personal recall misses stay local by default. `JARVIS_CLOUD_PERSONAL=queue` is an explicit opt-in and records that cloud has no personal context.

## Cloud queue and context

```mermaid
stateDiagram-v2
  [*] --> queued: general question while cloud unavailable
  queued --> running: worker claims job
  queued --> cancelled: owner cancels
  queued --> expired: TTL passes
  running --> done: provider answer
  running --> failed: provider error
  done --> delivered: one channel delivery
  delivered --> [*]
```

- Queue only when cloud is configured, policy is not `never`, and `JARVIS_CLOUD_QUEUE` is not off.
- A normalized duplicate question reuses the queued or running job.
- An attempted provider failure is reported and not queued again, so a paid request is not duplicated.
- Default context is none. `JARVIS_CLOUD_CONTEXT=recent` sends at most the last three safe user turns for a general question and records `context_sent`.
- Telegram and button results deliver once. Other channels read results from the jobs table.

## Voice flow

```mermaid
flowchart LR
  Mic[Button or Telegram voice] --> Heavy[Acquire heavy permit and governor]
  Heavy --> STT[Local transcription]
  STT --> Release[Release heavy permit and governor]
  Release --> Sensitive{Sensitive command?}
  Sensitive -->|Yes| Confirm[Ask local confirmation]
  Sensitive -->|No| Turn[Shared answer_turn]
  Turn --> TTS[Speech reply]
```

The heavy permit and governor are released before router, memory, cloud and TTS. Low-confidence speech asks for confirmation or text. Telegram voice needs device confirmation.

## Dashboard views

```mermaid
flowchart TD
  Browser[Owner browser] --> Direct[Next.js /api/direct owner check and allowlist]
  Direct --> Turns[GET /v1/turns]
  Direct --> Chunks[GET /v1/memory/chunks]
  Direct --> Queue[GET /v1/queue and POST cancel]
  Direct --> Voice[GET /v1/voice/status]
  Direct --> Nodes[GET /v1/nodes and /v1/workers]
```

The dashboard shows Conversations, Memory chunks, Queue, Voice status and Workers/Nodes. The gateway token stays on the Vercel server. Vault routes are not in the allowlist.

## Where models run

```mermaid
flowchart LR
  Watch[Magisk watchdog] --> Supervisor[jarvisd]
  Supervisor -->|Starts and monitors| Local[Local model services]
  Caller[Configured inference client] --> Local
  Caller -.->|Paired cluster transport| Peer[Node B model services]
```

The standard gateway uses offline chat and embedding implementations. Starting the supervisor alone does not connect those models to chat. Node B (the second A10) is required in the full setup, but the current build is not wired into chat yet. Records, scheduling and Telegram stay on A. See [service supervision](stage-04.md) and [pairing](stage-11.md).

## How recovery works

```mermaid
flowchart LR
  DB[(Primary database)] --> Seal[Encrypt snapshot and changes]
  Seal --> Store[Supabase]
  Store --> Key[Open with recovery key]
  Key --> Verify[Replay and verify in fresh database]
  Verify -->|Pass| Review[Inspect before switching]
  Verify -->|Fail| Keep[Keep original database]
```

Keep the recovery key offline. The optional plaintext search mirror is separate from encrypted recovery. Local snapshots may contain vault data. Protect them and follow the [recovery guide](stage-12.md) before testing a restore.
