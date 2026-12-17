# User flow

This page shows what the owner does in each channel.

## 1. First-time setup flow

```mermaid
flowchart TD
  Start[Start] --> Choose{Which install?}
  Choose -->|Linux source| Source[Run bash scripts/setup-all.sh]
  Choose -->|Standalone R1| R1[Download installer and follow STANDALONE.md]
  Choose -->|Android A10| A10[Follow A10_DEPLOYMENT.md and SETUP.md]
  Source --> Optional[Skip or add Groq, Telegram, Supabase]
  R1 --> Model[Download or verify R1 model]
  Model --> Verify[Installer checks gateway and generation]
  A10 --> Phone[Install package and boot service]
  Optional --> Test[Run xcore status and calculate 24 * 7]
  Verify --> Test
  Phone --> Test
  Test --> Ready[Ready for local use]
  Ready --> Dashboard{Want dashboard?}
  Dashboard -->|Yes| Vercel[Set Supabase, tunnel and Vercel variables]
  Dashboard -->|No| Done[Done]
  Vercel --> Done
```

## 2. Owner asks a personal question

```mermaid
flowchart TD
  Ask[Owner asks when did I see her] --> Resolve[Gateway resolves her from recent turns]
  Resolve -->|One person| Search[Search memory]
  Resolve -->|Many people| Clarify[Ask which person]
  Search -->|Found| Answer[Answer with source memory number]
  Search -->|Not found| Miss[Say I don't have that in memory]
  Miss --> Local[No cloud request by default]
```

## 3. Owner asks a general question

```mermaid
flowchart TD
  Ask[Owner asks a general question] --> Local{Local answer?}
  Local -->|Yes| Reply[Reply locally]
  Local -->|No| Cloud{Cloud ready?}
  Cloud -->|Yes| Send[Send to cloud]
  Send -->|Answer| Reply
  Send -->|Failure| Fail[Report failure, no duplicate queue]
  Cloud -->|No| Queue{Queue allowed?}
  Queue -->|Yes| Job[Save or reuse one job]
  Queue -->|No| Unavailable[Report unavailable]
  Job --> Later[Answer later and deliver once]
```

## 4. Owner uses Telegram

```mermaid
flowchart LR
  Owner[Owner] --> Bot[Telegram bot]
  Bot -->|text| Turn[Shared turn pipeline]
  Bot -->|voice| Voice[Voice pipeline]
  Voice --> Turn
  Turn --> Reply[Reply to chat]
  Turn -->|queued job| Later[Deliver result once when done]
```

Telegram voice needs device confirmation. Sensitive commands need local confirmation. Duplicate Telegram updates are ignored.

## 5. Owner uses the dashboard

```mermaid
flowchart TD
  Login[Sign in as owner] --> Overview[Overview]
  Overview --> Chat[Chat with route and job badges]
  Overview --> Conversations[Conversations from all channels]
  Overview --> Memory[Memory chunks and facts]
  Overview --> Queue[Queue and cancel]
  Overview --> Voice[Voice status]
  Overview --> Workers[Workers, patches and nodes]
  Overview --> Telemetry[Telemetry]
  Overview --> Vault[Local vault reveal]
```

The dashboard is read-only for most views. It can send chat, cancel a queued job, decide patches and manage tasks. It cannot read vault values through the direct proxy.

## 6. Owner checks privacy

```mermaid
flowchart TD
  Check[Privacy check] --> Turns[Open Conversations]
  Turns --> Redacted{Any secret visible?}
  Redacted -->|No| Chunks[Open Memory chunks]
  Redacted -->|Yes| Stop[Stop and report a bug]
  Chunks --> Queue[Open Queue]
  Queue --> Logs[Check logs and notifications]
  Logs --> Pass[No canary value found]
```

Use only synthetic canary values for this check. Never paste a real secret into a test.
