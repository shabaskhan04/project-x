# Usage

This page lists the common commands, routes, settings and dashboard actions.

## 1. Install and start

### Linux source checkout

```bash
git clone https://github.com/shabaskhan04/project-x.git
cd project-x
bash scripts/setup-all.sh
```

The setup asks for optional Groq, Telegram and Supabase settings. Press Enter to skip them for offline use.

### Standalone R1 installer

Follow [docs/STANDALONE.md](../docs/STANDALONE.md). The installer downloads or verifies the R1 model, registers it with a 700 MB memory estimate, starts the gateway and checks inference.

### Android A10

Follow [docs/A10_DEPLOYMENT.md](../docs/A10_DEPLOYMENT.md) and [SETUP.md](../SETUP.md). The phone runs the gateway. The dashboard runs on Vercel.

## 2. Daily commands

```bash
xcore status
xcore chat "calculate 24 * 7"
xcore chat "remember I saw Priya at Luigi's yesterday."
xcore chat "when did I see her?"
xcore chat "what is the name of that restaurant?"
xcore reminders add "tomorrow at 09:00" "Send the form"
xcore reminders
xcore tasks
xcore restart
xcore diagnose
```

With the standalone R1 launcher, use `xcore-r1` instead of `xcore`.

### Memory examples

```text
remember I saw Priya at Luigi's yesterday.
when did I see her?
what is the name of that restaurant?
```

Expected behavior:

- The first line saves a memory chunk with person `priya`, place `luigi's`, tags `visit restaurant` and yesterday's date.
- The second line answers with Priya, Luigi's, the date and `Source: memory #N.`
- The third line resolves `that restaurant` to Luigi's and answers from memory.
- If there is no matching memory, the reply is `I don't have that in memory.` and no cloud request is made by default.

## 3. Gateway routes

| Method | Path | Scope | Purpose |
| --- | --- | --- | --- |
| GET | `/v1/status` | status | Gateway state |
| POST | `/v1/chat` | chat plus memory/time/status scopes for non-local | Shared turn pipeline |
| GET | `/v1/turns` | status | Recent durable turns |
| GET | `/v1/memory/chunks` | memory:read | Memory chunks, facts and embedding state |
| GET | `/v1/queue` | status | Cloud queue jobs |
| POST | `/v1/queue/{id}/cancel` | admin | Cancel a queued job or request cancel for a running job |
| GET | `/v1/voice/status` | status | Voice capability status |
| GET | `/v1/workers` | worker | Worker nodes and leases |
| GET | `/v1/nodes` | status | Cluster nodes |
| GET | `/v1/telemetry` | status | Device and API telemetry |
| GET | `/v1/indexing` | admin | Embedding indexes |
| POST | `/v1/indexing` | admin | Create, activate, rebuild, delete, stale or step an index |

The full contract is in [docs/openapi.json](../docs/openapi.json).

## 4. Environment variables

Set these privately where `jarvis serve` starts. Never put secrets in arguments, logs or the repository.

| Variable | Default | Meaning |
| --- | --- | --- |
| `JARVIS_PORT` | `8765` | Loopback HTTP port |
| `JARVIS_LAN` | off | Optional private LAN address. Keep off unless the network is encrypted |
| `JARVIS_BOT_TOKEN` | unset | Enables the owner-only Telegram bot |
| `JARVIS_CLOUD_POLICY` | `never` | `never`, `ask` or `always` |
| `JARVIS_CLOUD_PROFILE` | unset | `groq`, `openai`, `anthropic`, `xai` or `cerebras` |
| `JARVIS_CLOUD_KEY` | unset | Provider key. Keep it private |
| `JARVIS_CLOUD_MODEL` | provider default | Cloud model name |
| `JARVIS_CLOUD_CONTEXT` | off | `recent` sends at most the last 3 safe user turns for a general question |
| `JARVIS_CLOUD_PERSONAL` | off | `queue` opts personal recall misses into the cloud queue |
| `JARVIS_CLOUD_QUEUE` | on | `0`, `off` or `never` disables queueing |
| `JARVIS_CLOUD_QUEUE_TTL` | 7 days | Queue expiry in seconds |
| `JARVIS_CLOUD_QUEUE_MAX` | 100 | Maximum queued or running jobs |
| `JARVIS_CLOUD_TOKENS` | unset | Daily token limit |
| `JARVIS_CLOUD_MICROS` | unset | Daily cost limit |
| `JARVIS_CLOUD_CALL_MICROS` | unset | Per-call cost limit |
| `JARVIS_VOICE_REPLY` | off | `1` adds best-effort audio replies |
| `WHISPER_MODEL` | unset | Local speech model |
| `JARVIS_INPUT`, `JARVIS_MIC`, `JARVIS_KEY`, `JARVIS_BUTTON` | unset | Local button and microphone settings |
| `JARVIS_TASK_KEEP_DAYS`, `JARVIS_TASK_MAX` | 30, 500 | Finished task retention |

Cloud still needs `jarvis cloud on` on the local socket.

## 5. Dashboard use

1. Sign in as the owner.
2. Open **Chat** to ask X. The reply shows route, job, memory and context badges.
3. Open **Conversations** to see turns from every channel.
4. Open **Memory** to see facts, memory chunks and embedding state.
5. Open **Queue** to see offline cloud questions and cancel a queued job.
6. Open **Voice** to see which speech tools the phone reports.
7. Open **Workers** to see worker leases, patches and cluster nodes.
8. Open **Telemetry** for battery, temperature, CPU, memory, storage and API use.
9. Open **Vault** to reveal a local vault file. Values hide after 15 seconds.

The dashboard token stays on the Vercel server. Vault routes are not in the direct allowlist.

## 6. Embeddings

Embeddings are optional. Exact and full-text search work without them.

```bash
llama-server --host 127.0.0.1 --port 8081 --embedding -m "$models_dir/embed.gguf"
xcore embedding set local bge-small-en-v1.5 http://127.0.0.1:8081/v1/embeddings
xcore indexing create local bge-small-en-v1.5
xcore indexing step
```

When an embedding backend is enabled and no active index exists, the gateway creates and activates the matching index on start. The background loop indexes new chunks incrementally.

## 7. Voice

Voice is off by default. It needs:

- `whisper-cli` from whisper.cpp
- `ffmpeg` with `libopus`
- `espeak-ng`
- a capture and playback tool such as `tinycap` and `tinyplay`, or Termux
- `WHISPER_MODEL` and input variables

Memory estimates:

- gateway: 25-50 MB
- local embedder: 60-90 MB
- Whisper: 120-160 MB transient
- espeak: 10-20 MB transient

These are estimates. Measure them on the real phone.
