# Happy path

This is one complete path from setup to a useful answer. It uses synthetic data only.

## Path A: memory capture and recall

```mermaid
sequenceDiagram
  participant Owner
  participant Gateway
  participant Brain
  participant DB
  participant Dashboard

  Owner->>Gateway: remember I saw Priya at Luigi's yesterday.
  Gateway->>Gateway: check input and resolve references
  Gateway->>Brain: handle Remember
  Brain->>DB: save chunk with people priya, place luigi's, tags visit restaurant, date yesterday
  Brain-->>Gateway: Saved.
  Gateway->>DB: record user and assistant turns with route memory_capture and memory id
  Gateway-->>Owner: Saved.

  Owner->>Gateway: when did I see her?
  Gateway->>DB: read recent turns for people
  Gateway->>Gateway: replace her with priya
  Gateway->>Brain: handle personal recall
  Brain->>DB: search chunks and metadata
  DB-->>Brain: match chunk 1
  Brain-->>Gateway: You saw Priya at Luigi's on date. Source: memory #1.
  Gateway->>DB: record turns with route memory and memory id 1
  Gateway-->>Owner: You saw Priya at Luigi's on date. Source: memory #1.

  Owner->>Gateway: what is the name of that restaurant?
  Gateway->>DB: read recent turns for restaurant place
  Gateway->>Gateway: replace that restaurant with luigi's
  Gateway->>Brain: handle personal recall
  Brain->>DB: search chunks and metadata
  DB-->>Brain: match chunk 1
  Brain-->>Gateway: You saw Priya at Luigi's on date. Source: memory #1.
  Gateway-->>Owner: You saw Priya at Luigi's on date. Source: memory #1.

  Owner->>Dashboard: open Conversations
  Dashboard->>Gateway: GET /v1/turns
  Gateway-->>Dashboard: turns with route, memory id and redaction flags
```

## Path B: offline cloud queue

```mermaid
sequenceDiagram
  participant Owner
  participant Gateway
  participant DB
  participant Worker
  participant Provider
  participant Telegram

  Owner->>Gateway: What is the capital of France?
  Gateway->>Gateway: preflight sees cloud offline or disabled
  Gateway->>DB: create queued job with channel telegram, reply target, TTL and reason
  Gateway-->>Owner: I don't have that offline. I saved this as job #1.
  Owner->>Gateway: what is the capital of france?
  Gateway->>DB: find same normalized queued question
  DB-->>Gateway: existing job #1
  Gateway-->>Owner: same job #1, no duplicate

  Note over Worker: Network returns
  Worker->>DB: claim job #1
  Worker->>Provider: send screened question
  Provider-->>Worker: Paris.
  Worker->>DB: save result and mark done
  Worker->>Telegram: deliver result once
  Telegram-->>Owner: Paris.
  Worker->>DB: mark delivered
```

## Path C: general question with cloud ready

```mermaid
sequenceDiagram
  participant Owner
  participant Gateway
  participant Brain
  participant Cloud
  participant DB

  Owner->>Gateway: What is the capital of France?
  Gateway->>Brain: handle question
  Brain-->>Gateway: local miss
  Gateway->>Gateway: preflight ready
  Gateway->>Cloud: send question with no context by default
  Cloud-->>Gateway: Paris.
  Gateway->>DB: record turns with route cloud and cloud_reason ready
  Gateway-->>Owner: Paris.
```

If `JARVIS_CLOUD_CONTEXT=recent` is set, the gateway sends at most the last 3 safe user turns and records `context_sent: true`. It never sends assistant turns or secrets.

## Path D: voice freeform

```mermaid
sequenceDiagram
  participant Owner
  participant Voice
  participant Gateway
  participant Brain
  participant TTS

  Owner->>Voice: press button and speak
  Voice->>Voice: acquire heavy permit and governor
  Voice->>Voice: transcribe locally
  Voice->>Voice: release heavy permit and governor
  Voice->>Gateway: send transcript to shared turn pipeline
  Gateway->>Brain: handle transcript
  Brain-->>Gateway: reply
  Gateway->>TTS: optional speech reply
  TTS-->>Owner: speak reply
```

If the transcript is a sensitive command, the gateway asks for local confirmation first. If confidence is low, it asks for confirmation or text. Telegram voice needs device confirmation.

## Path E: dashboard queue cancel

```mermaid
sequenceDiagram
  participant Owner
  participant Dashboard
  participant Gateway
  participant DB

  Owner->>Dashboard: open Queue
  Dashboard->>Gateway: GET /v1/queue
  Gateway->>DB: list cloud jobs
  DB-->>Gateway: jobs
  Gateway-->>Dashboard: jobs with state and reason
  Owner->>Dashboard: click Cancel on job #1
  Dashboard->>Gateway: POST /v1/queue/1/cancel
  Gateway->>DB: mark queued job cancelled
  Gateway-->>Dashboard: cancelled true
  Dashboard-->>Owner: Job #1 cancelled.
```

## What to look for

- The reply names the right person and place.
- The reply includes `Source: memory #N.` for memory answers.
- A missing personal memory says `I don't have that in memory.` and does not call cloud.
- A duplicate offline question does not create a second job.
- A failed provider attempt does not create a duplicate job.
- The dashboard shows route, job, memory and context badges.
- No vault canary appears in turns, chunks, queue, logs or dashboard.
