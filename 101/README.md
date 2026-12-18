# Project-X 101

This folder is the simple guide to Project-X. It explains what the system does, how a request moves through it, how to set it up, how to use it, and what is still not proven on a real phone.

Start here:

| File | What it answers |
| --- | --- |
| [01-flow.md](01-flow.md) | Detailed flow with Mermaid diagrams |
| [02-usage.md](02-usage.md) | Commands, routes, environment variables and dashboard use |
| [03-happy-path.md](03-happy-path.md) | One complete happy path from setup to answer |
| [04-user-flow.md](04-user-flow.md) | What the owner does on phone, Telegram, voice and dashboard |
| [05-checklist.md](05-checklist.md) | Setup and verification checklist |
| [honesty.md](honesty.md) | Plain explanation for a 10-year-old: how to set up, how it works, what works and what does not |
| [06-troubleshooting.md](06-troubleshooting.md) | Common problems and safe fixes |
| [07-glossary.md](07-glossary.md) | Simple meanings of words used in this project |

## The short version

Project-X is a private assistant. It runs on your own device. It keeps your facts, reminders, tasks and memory in SQLite. Local rules, memory and reminders work offline. The full setup requires a cloud provider, embeddings, the dashboard, Telegram, voice, MCP tools, Google accounts, Supabase backup and sync, encrypted relay, LAN access, the morning brief, laptop tools and a second A10. A local chat model and the Linux coding worker are optional. A local chat model is not needed.

The main rule is simple: **your secrets stay on your device**. Vault values are copied by plain code. They never go into a model prompt, a cloud request, a log, a turn, a memory chunk or the dashboard.

## Required and optional

Required in the full setup: cloud provider, embeddings, dashboard, Telegram,
voice, MCP tools and morning brief, Google accounts and OAuth, Supabase backup
and sync, encrypted relay, LAN HTTP access, laptop tools, and the second A10
compute node. The second A10 is required but not wired into chat yet; its
pairing is host-tested only.

Optional: the local chat model (R1/Qwen) is not needed. The Linux coding worker
can be set up later. Setup prompts still let you press Enter to stay offline;
add the service later with `xcore setup`.

## What changed in this pass

- Every text channel uses one shared turn pipeline.
- Migration 015 adds durable turns and cloud queue metadata.
- Memory capture stores people, place, tags and time.
- Personal recall resolves recent pronouns and places, and asks when it is unsure.
- Offline cloud questions queue safely with dedupe, TTL, cancel and one delivery.
- Cloud context is off by default. You can opt in to recent context.
- Voice freeform speech uses the same pipeline and releases heavy resources early.
- The dashboard has Conversations, Memory chunks, Queue, Voice status and Workers/Nodes views.
- Standalone R1 registration uses a 700 MB memory estimate.
- Embeddings are required in the full setup. An enabled embedding backend auto-creates and activates its index on first start.
- Setup wording and docs now mark the confirmed required services. A local chat model is not needed and the Linux worker is optional.

## Honest status

Host tests pass. The real Galaxy A10, live cloud provider, real speech engines, real embedder memory and live Vercel deployment are still unverified. See [honesty.md](honesty.md) and [docs/device-checklist.md](../docs/device-checklist.md).
