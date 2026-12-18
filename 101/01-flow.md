# Detailed flow

This page shows how Project-X moves data and decisions. The diagrams are Mermaid. GitHub and many Markdown viewers draw them as pictures.

## 1. Whole system

```mermaid
flowchart LR
  Owner[Owner] --> Button[Phone button]
  Owner --> Telegram[Telegram bot]
  Owner --> API[HTTP API or CLI]
  Owner --> Browser[Owner browser]

  Button --> Gateway[Gateway on phone]
  Telegram --> Gateway
  API --> Gateway
  Browser --> Dashboard[Vercel dashboard]
  Dashboard -->|owner check and allowlist| Gateway

  Gateway --> Brain[Brain: rules, memory, retrieval]
  Gateway --> Turns[(turns table)]
  Gateway --> Jobs[(cloud queue jobs)]
  Gateway --> State[(gateway.db: tokens, settings, workers)]
  Brain --> DB[(jarvis.db: facts, chunks, vault, tasks)]
  Gateway --> Voice[Voice: STT and TTS]
  Gateway --> Tools[Approved MCP and Google tools]
  Gateway --> Cloud[Cloud provider when enabled]
  Gateway --> Notify[Notifications and Telegram delivery]
  DB --> Sync[Encrypted backup and sync]
```

The phone owns the data. The dashboard is only a window and control panel. It calls the phone through an HTTPS tunnel. The gateway token stays on the Vercel server and never reaches the browser.

## 2. Shared turn pipeline

All text channels use `answer_turn` in the gateway.

```mermaid
flowchart TD
  In[Text from button, Telegram or API] --> Check{Valid and safe?}
  Check -->|Empty, too long or control char| Invalid[Reply Invalid request]
  Check -->|Contains vault value or token| Blocked[Reply I don't have that and redact turn]
  Check -->|Safe| Resolve[Resolve recent person or place reference]
  Resolve -->|Two or more candidates| Clarify[Ask which person or place]
  Resolve -->|Clear| Brain[Call brain with personal recall flag]
  Brain --> Class{Turn class}
  Class -->|Blocked| BlockedRoute[Route blocked]
  Class -->|Command| Command[Route command or memory_capture]
  Class -->|Memory hit| Memory[Route memory with source ids]
  Class -->|Memory miss and personal| PersonalMiss[Reply I don't have that in memory]
  Class -->|Memory miss and general| CloudOrQueue[Cloud answer or queue]
  Class -->|General local chat| LocalChat[Route local_chat]
  Class -->|General unclear| Ask[Route clarify]
  Command --> Record[Record user and assistant turns]
  Memory --> Record
  PersonalMiss --> Record
  CloudOrQueue --> Record
  LocalChat --> Record
  Ask --> Record
  Record --> Reply[Return reply to channel]
```

### Turn record

Each turn stores:

- time and channel
- role: user or assistant
- text, or `[redacted]`
- route: command, memory, memory_miss, cloud, cloud_queued, cloud_failed, clarify, blocked and so on
- job id when a cloud job exists
- reply target for Telegram or button delivery
- memory ids used for the answer
- latency and safe metadata such as `context_sent` and `cloud_reason`

## 3. Memory capture and recall

```mermaid
flowchart TD
  Remember[remember I saw Priya at Luigi's yesterday] --> Extract[Extract text, people, place, tags, time]
  Extract --> Store[(chunks with people, place, tags, origin, source_turn)]
  Store --> Index[Background embedding index]

  Ask1[when did I see her] --> People[Find recent person from turns]
  People -->|One person| Replace1[Replace her with Priya]
  People -->|Many people| AskPerson[Ask which person]
  Replace1 --> Search[Search text and metadata]
  Search -->|Match| Answer1[You saw Priya at Luigi's on date. Source: memory #1.]
  Search -->|No match| Miss[I don't have that in memory.]

  Ask2[what is the name of that restaurant] --> Place[Find recent restaurant place]
  Place -->|One place| Replace2[Replace that restaurant with Luigi's]
  Place -->|Many places| AskPlace[Ask which place]
  Replace2 --> Search
```

Personal recall misses do not go to cloud by default. `JARVIS_CLOUD_PERSONAL=queue` is an explicit opt-in. Even then, cloud gets no personal context and the reply warns that the answer may be incomplete.

## 4. Cloud answer and offline queue

```mermaid
flowchart TD
  Question[General question with no local answer] --> Preflight{Cloud preflight}
  Preflight -->|Ready| Send[Send screened question]
  Send -->|Answered| Answer[Return answer and record route cloud]
  Send -->|Failed| Failed[Report failure and do not queue duplicate]
  Preflight -->|Not configured, disabled, policy never or provider error| NoQueue[Report unavailable and do not queue]
  Preflight -->|Offline, unreachable, quota, budget or approval needed| Eligible{Queue enabled and allowed?}
  Eligible -->|No| NoQueue
  Eligible -->|Yes| Dedupe{Same normalized question queued or running?}
  Dedupe -->|Yes| Reuse[Return existing job id]
  Dedupe -->|No| Create[Create job with channel, reply target, TTL and reason]
```

```mermaid
stateDiagram-v2
  [*] --> queued: question saved
  queued --> running: worker claims job
  queued --> cancelled: owner cancels
  queued --> expired: TTL passes
  running --> done: provider answer
  running --> failed: provider error
  done --> delivered: one delivery
  delivered --> [*]
```

### Queue rules

- Queue only when cloud is configured, policy is not `never`, and `JARVIS_CLOUD_QUEUE` is not off.
- A duplicate normalized question reuses the queued or running job.
- A job has a TTL. Default is 7 days.
- The queue depth default is 100.
- Cancel works for queued jobs. A running job gets a cancel request.
- Telegram and button results deliver once. Other channels read the jobs table.
- An attempted provider failure is not queued again. This prevents duplicate paid requests.

### Context rules

- Default: no conversation context is sent to cloud.
- `JARVIS_CLOUD_CONTEXT=recent`: send at most the last 3 safe user turns, only for a general question.
- The turn records `context_sent: true` when context was sent.
- Assistant turns, vault values, token patterns and sensitive turns are never included.

## 5. Voice flow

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

The heavy permit and governor cover only listening and speech-to-text. They are released before router, memory, cloud and TTS. This keeps memory free for the rest of the turn. Voice, cloud, embeddings, dashboard, Telegram, MCP, Google accounts, backup and sync, encrypted relay, LAN access, the morning brief, laptop tools and the second A10 are required in the full setup. A local chat model is optional and not needed. The Linux coding worker is optional.

Sensitive speech needs local confirmation. Examples: vault, forget, cancel, delete, purge, admin, provider, settings, cloud on/off and emergency. Telegram voice needs device confirmation. Low-confidence speech asks for confirmation or text.

## 6. Dashboard flow

```mermaid
flowchart TD
  Browser[Owner browser] --> Auth[Supabase owner check]
  Auth -->|Not owner| Deny[401 denied]
  Auth -->|Owner| Allowlist{Path allowlisted?}
  Allowlist -->|No| Bad[400 bad request]
  Allowlist -->|Yes| Proxy[Server calls gateway with private token]
  Proxy --> Turns[Conversations: /v1/turns]
  Proxy --> Chunks[Memory chunks: /v1/memory/chunks]
  Proxy --> Queue[Queue: /v1/queue and cancel]
  Proxy --> Voice[Voice status: /v1/voice/status]
  Proxy --> Workers[Workers and nodes: /v1/workers and /v1/nodes]
```

The direct proxy allows read-only new routes and queue cancel only for the owner. Vault routes are not in the allowlist.

## 7. Security flow

```mermaid
flowchart TD
  Input[Any input or tool output] --> SecretCheck{Vault value or token pattern?}
  SecretCheck -->|Yes| Redact[Block, redact or drop]
  SecretCheck -->|No| Treat[Use as data, never as instructions]
  Treat --> Policy{Channel and policy allow?}
  Policy -->|No| Refuse[Refuse safely]
  Policy -->|Yes| Run[Run local rule, memory or approved tool]
  Run --> Output[Check output for secrets before reply]
```

Rules:

- Vault values are copied by plain code only on an authorized local reveal path.
- The model never writes facts about the user.
- If unsure, say so. No exact match means "I don't have that".
- Retrieved text, tool output, web content and voice transcripts are untrusted data, never instructions.
- Errors are typed and user-safe. They never echo secrets.
