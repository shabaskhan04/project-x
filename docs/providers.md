# Project-X provider profiles

## Cloud-first architecture

Project X is cloud-first with an offline-capable deterministic core. Cloud
providers supply conversation, reasoning, planning, extraction, research
analysis, summarization and agent decisions. The canonical store, identity,
Telegram, voice, auth, permissions, provider credentials, MCP execution and
schedules stay on Device A (X Core). Device B (X Cortex) owns the eight agents,
graph, retrieval, workflows and reflection, and sends every model request
through Device A over the paired mTLS channel. **Device B never holds a cloud
provider key.**

No local model is required or started by default. R1/llama.cpp remains as an
optional add-on (`jarvis-local-inference-<arch>.tar.zst`). `xcore setup` does
not ask for or download a conversational GGUF. Embeddings and voice are
independent and optional: local embeddings (llama.cpp `--embedding` or the
optional add-on), authorized cloud embeddings, and keyword-only search work
separately. Voice Whisper models are optional.

Cloud use stays off until the owner enables it (`jarvis cloud on` or the
dashboard). Profiles fill in the API format and HTTPS endpoint. You must still
supply a key and model. An API key does not prove a free account: every cloud
provider defaults to cost `unknown`. Set `cost: "free"` only after verifying a
zero-cost entitlement with no metered overage. No profile upgrades
automatically. The gateway adapter currently uses bounded non-streaming
requests so redaction, budgets and JSON validation finish before a reply is
shown or stored; providers that support SSE are listed in the capability
flags as `provider_streaming: true`, `streaming: false`.

Set `JARVIS_CLOUD_PROFILE` to one of these names:

| Profile | API format | Endpoint |
| --- | --- | --- |
| `groq` | OpenAI-compatible chat completions | `https://api.groq.com/openai/v1/chat/completions` |
| `gemini` (alias `google`) | OpenAI-compatible chat completions | `https://generativelanguage.googleapis.com/v1beta/openai/chat/completions` |
| `openrouter` | OpenAI-compatible chat completions | `https://openrouter.ai/api/v1/chat/completions` |
| `openai` | OpenAI chat completions | `https://api.openai.com/v1/chat/completions` |
| `anthropic` | Anthropic messages | `https://api.anthropic.com/v1/messages` |
| `xai` | OpenAI-compatible chat completions | `https://api.x.ai/v1/chat/completions` |
| `cerebras` | OpenAI-compatible chat completions | `https://api.cerebras.ai/v1/chat/completions` |

Provider APIs were checked against current official documentation (19 Nov
2026): Groq and Gemini expose OpenAI-compatible chat, tool calling, JSON mode
and SSE; OpenRouter and Cerebras support tool calling and structured outputs
for supported models and SSE; OpenAI supports tools, structured outputs and
SSE. All return HTTP 429 for rate limits. Free tiers are model- and
account-specific: Groq has per-model free limits; Gemini limits depend on the
model/project tier; OpenRouter `:free` variants have RPM/day limits; Cerebras
free trial credits depend on a verified payment method and expire; OpenAI has
no general free API tier verified. This is why the gateway never infers `free`
from a provider name.

`JARVIS_CLOUD_API` and `JARVIS_CLOUD_URL` can override the profile. Any other
HTTPS OpenAI-compatible or Anthropic-compatible endpoint can be configured
directly with `JARVIS_CLOUD_API` plus `JARVIS_CLOUD_URL`, without a profile.
All profiles still need the existing `JARVIS_CLOUD_POLICY`, limits, probes and
`jarvis cloud on` switch from [Stage 08](stage-08.md). Keep keys in private
process configuration, not in shell history or the repository.

## Coding worker backend

The Linux coding worker is optional and can be set up later. It is in
[tools/worker](../tools/worker/README.md) and accepts an optional coding
backend. OpenCode is one supported backend:

```json
{
  "repo": "/absolute/path/to/approved-repo",
  "base": "HEAD",
  "task": "Fix the failing parser test",
  "backend": ["opencode", "run", "{task}"],
  "tests": [["cargo", "test", "--workspace"]],
  "network": false
}
```

The worker clears environment variables, removes the git remote, uses a
disposable checkout and never pushes. `network: false` requires Linux user and
network namespaces. If they are unavailable, the worker refuses the job unless
the owner explicitly sets `network: true` for a trusted job.

## Embeddings

Embeddings are required in the full setup. `xcore setup` asks for a local
embedding model (for example bge-small-en-v1.5 Q8) or a loopback URL. With a
model path it starts `llama-server --embedding`, sets the embedding endpoint,
creates/activates the index and turns indexing on. You can also set a cloud
embedding provider manually. Keep API and local vectors in separate model or
version indexes. Local text search remains the fallback when the embedder is
absent or stopped.

## Provider manager (BYOK, gateway.db)

`jarvis providers` lists owner-configured providers. Add a provider with the
API key piped on stdin (never in arguments or shell history):

```sh
echo -n "$MY_KEY" | jarvis providers add groq groq llama-3.1-8b-instant --key
jarvis providers test groq
jarvis providers disable groq
jarvis providers remove groq
```

Supported kinds: `groq`, `openai`, `openrouter`, `google`, `gemini`, `anthropic`,
`xai`, `cerebras`, `custom`, `local`. Optional endpoint argument overrides the
default; local/custom endpoints must be HTTPS or loopback HTTP. The key is
stored only in `gateway.db` and is never returned by a route, log or CLI output.
Listing shows `has_key`. Adding a provider is an explicit owner action; it does
not enable cloud spending by itself — `jarvis cloud on` is still required for
cloud jobs. `xcore setup` accepts `XCORE_CLOUD_KIND` (default `groq`), plus
`XCORE_CLOUD_KEY`, `XCORE_CLOUD_MODEL` and, for `custom`, `XCORE_CLOUD_URL`.

Routing modes (`jarvis routing`, `jarvis routing set MODE [role=provider ...]`):

- `automatic` (default): **cloud-first**. Orders eligible cloud providers by
  cost (`free`, then `unknown`), then any explicitly enabled local model. It
  never selects an explicitly `paid` provider.
- `cost_optimized`: same cloud-first order as `automatic`; excludes paid.
- `free_only`: only providers explicitly marked `cost: "free"` (plus loopback
  local), then local model. `unknown` and `paid` are skipped.
- `cloud_preferred`: all enabled cloud providers in cost order, then local.
- `local_preferred` / `offline_only`: local first or local only (legacy R1
  use).
- `manual`: only the explicit role target; never silently falls back.
- `quality_optimized`: ranks stronger cloud kinds first, then local.

Roles: `simple`, `conversation`, `reasoning`, `tools`, `coding`, `embeddings`,
`stt`, `tts`. Role values accept `provider`, `provider:model` or `local:model`.
On Device B, agents map to roles for per-agent model preferences: planning,
research and reflection use `reasoning`; knowledge_graph, productivity,
workflow and monitoring use `tools`; memory uses `conversation`. The peer
request carries this role and Device A applies its provider chain. Unknown
cost providers are never used by `free_only`; sensitive data and offline mode
never select a cloud target. A successful auth test is not proof of free usage.

When no authorized provider is ready (no key, cloud off, `free_only` with no
verified free provider, quota/budget block, network down, or `offline_only`),
the assistant runs in deterministic mode: memory recall, exact facts, graph and
keyword search, reminders, scheduling, calculations, basic commands, explicit
memory storage, notifications and predefined workflows keep working. Jobs that
need intelligence are stored in the durable queue with expiry, cancellation,
deduplication and owner reconfirmation (`JARVIS_CLOUD_POLICY=ask`). They resume
when a provider becomes available. The system never reports an offline AI task
as complete. Daily request/token/micro budgets and per-provider limits are
enforced in `reserve_cloud`; provider health and quota cooldown are recorded
and checked before requests.

Optional local llama.cpp-compatible model (R1 add-on; not needed for normal
cloud-first operation, never auto-enabled by `automatic`):

```sh
jarvis models add qwen /path/models/qwen2.5-0.5b.gguf \
  --sha256 <hex> --endpoint http://127.0.0.1:8080/v1/chat/completions \
  --context 2048 --threads 2 --required-mb 700 --command /path/llama-server
jarvis models enable qwen
jarvis models test qwen
```

Only one local model is enabled at a time. The gateway checks available memory
before spawning, verifies the optional SHA-256, adds `-t N` only for llama
binaries without an explicit thread flag, applies startup/generation timeouts
and idle unload, and falls back to deterministic rules when the model is
missing or fails. `models test` only probes the endpoint; it is not real
inference evidence.

Embeddings: `jarvis embedding` shows config; `jarvis embedding set local
all-MiniLM-L6-v2 http://127.0.0.1:8080/v1/embeddings` stores metadata
(provider/model/dimensions/key in gateway state); cloud embedding keys are
piped with `--key`; `jarvis embedding off` disables semantic vectors and
falls back to lexical search. Chunk vectors record provider, revision,
quantization, normalization, hash, index status and privacy class.

Google accounts: `jarvis google accounts`, `jarvis google authorize CLIENT_ID
REDIRECT_URI SCOPES`, `jarvis google complete CODE STATE CLIENT_ID [--secret]`,
`jarvis google disconnect ID`. PKCE S256, single-use state (10 minute expiry),
loopback or HTTPS redirect, offline refresh with rotation, revoked-account
detection and token renewal. Tokens are never printed. MCP servers can use a
shared account with `"oauth": {"google_account": ID, "scope": "..."}`.
