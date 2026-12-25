# Project X cloud-first intelligence architecture

Date: 2026-12-24. This document records the owner's cloud-first architecture
change and exactly what this repository does for each part. Offline agentic
intelligence is no longer a requirement. R1 remains available as an optional,
disabled-by-default add-on. No feature was removed and no external service was
pushed or deployed.

## Roles

| Component | Owns | Never sends / holds |
|---|---|---|
| **Device A — X Core** (`jarvis`, `jarvisd`) | Assistant identity, user interaction, Telegram, voice, canonical memory (`jarvis.db`), vault, authentication, permissions, provider manager, API credentials, device control, MCP execution, schedules, final response delivery | Vault values in prompts/logs (existing invariant) |
| **Device B — X Cortex** (`cortexd`) | Eight specialized agents, knowledge graph, memory extraction proposals, semantic retrieval, background workflows, research orchestration, context enrichment, reflection, agent coordination | Cloud API credentials; it sends model requests only through the paired Device A gateway (`inference.request` over mTLS) |
| **Cloud APIs** | Conversation, reasoning, planning, structured memory/relationship extraction, tool selection, research analysis, summarization, agent decisions | Complete memory database or vault data; only the minimum authorized context for one request |

All cloud requests go through Device A's existing authorized provider gateway.
Peer inference on Device A is owner-gated (`/v1/cortex/peer`), daily-token
limited, vault-refusing, and never forwards back to Cortex. Which agent tools
run on Device A (including production https `web.search`/`web.read`) and which
run on Device B (loopback-only `web.search`, no `web.read`) is documented in
[TOOL_EXECUTION.md](TOOL_EXECUTION.md).

## Cloud-first routing and providers

Implemented in `crates/jarvis-gateway/src/providers.rs` and
`src/cloud/{mod,runtime,http}.rs`.

- Provider kinds: `groq`, `gemini`/`google`, `openrouter`, `cerebras`,
  `openai`, `anthropic`, `xai`, `custom`, `local`. Optional endpoint override;
  HTTPS required for cloud, loopback HTTP for local.
- Every cloud provider defaults to `cost: "unknown"`. A key or provider name
  does not prove a free account. `free_only` routes only to providers explicitly
  marked `cost: "free"` (or loopback); `automatic`/`cost_optimized` order free
  then unknown then an explicitly enabled local model, and **never pick an
  explicitly paid provider**. Paid routes need an explicit
  `cloud_preferred`/`quality_optimized`/`manual` choice.
- Modes: `automatic` (cloud-first default), `cost_optimized`, `free_only`,
  `cloud_preferred`, `local_preferred`, `offline_only`, `manual`,
  `quality_optimized`. Role assignments accept `provider`, `provider:model`,
  `local:model`.
- Per-agent model preference: Device B maps agents to provider roles
  (`planning`/`research`/`reflection` → `reasoning`; `knowledge_graph`/
  `productivity`/`workflow`/`monitoring` → `tools`; `memory` →
  `conversation`) and sends the role in the peer request; Device A resolves
  that role's chain.
- Existing controls kept: fallback rotation on rate/budget/provider-specific
  failure, provider health (`ok`/`degraded`/`error`/`quota`/`budget`), 429
  quota cooldown with `retry_at` persisted, daily token/micro budgets and
  per-call limits through `reserve_cloud`, secret/vault refusal, redaction of
  private fields, JSON output validation for agent expectations, bounded
  requests and tool calling (`read_file`, `write_file`, `list_dir`, `run`,
  `mcp_call` for cloud agent jobs).
- Structured JSON: agent prompts require one JSON object; Device B accepts
  `{action,args}`, `{tool,arguments}`, `{final}` and `{clarify}`. The peer
  `expect: "json"` path rejects invalid JSON with `invalid_model_output`.
- Streaming: providers support SSE, but the gateway adapter uses bounded
  non-streaming requests so redaction, budgets and JSON checks finish first.
  Provider capabilities report `provider_streaming: true`, `streaming: false`.
  This is listed as a limitation, not claimed as implemented.
- API check sources (19 Nov 2026): Groq API reference/rate limits, Google
  Gemini OpenAI compatibility and rate limits, OpenRouter API/limits, Cerebras
  OpenAI compatibility/rate limits, OpenAI chat/rate limits. Free-tier terms are
  model-, project- and account-specific and are never inferred in code.
- `xcore setup` now accepts `XCORE_CLOUD_KIND` (default `groq`), plus
  `XCORE_CLOUD_KEY`, `XCORE_CLOUD_MODEL` and `XCORE_CLOUD_URL` for `custom`. It
  verifies the key against the provider's model endpoint and writes the
  matching profile (`google` for gemini). Python setup/fake-server test
  `ci/xcore-setup-test.sh` covers Groq and Gemini plus optional embeddings and
  voice.

## Local inference disabled by default

- No GGUF, R1 model or llama-server start is part of normal setup, boot, or the
  `automatic` route. `release/services.toml` has no enabled service.
- `tools/package.py` builds three archives per ABI:
  1. Primary lightweight (`jarvis-0.1.0-<arch>.tar.zst`): gateway, CLI, whisper,
     espeak-ng, speech data, docs/configs/scripts; no `llama-server`, no
     `llama-embedding`, no `profiles/`.
  2. Cortex lightweight (`jarvis-cortex-0.1.0-<arch>.tar.zst`): `cortexd`,
     `cortex-bench`, start/install scripts, env examples, docs.
  3. Optional local inference add-on
     (`jarvis-local-inference-0.1.0-<arch>.tar.zst`): `llama-server`,
     `llama-embedding`, `profiles/s1.toml`, `fetch-models`, license, README.
     No model file is included.
- `ci/release.sh` verifies checksums/manifests, ELF machine, absence of model
  files, and that Primary has no llama/profiles while the add-on has them.
- `cortexd` (Device B): cloud model agents are on by default and use Device A
  peer inference first. A local Device B chat endpoint is ignored for agents
  unless `CORTEX_LOCAL_AGENT=1` or `CORTEX_AGENT_MODE=local`. All eight built-in
  agent definitions now allow cloud routing. `CORTEX_AGENT_MODE=deterministic`
  keeps agents fully offline and deterministic.
- Device A local agent fallback tries the authorized cloud provider first
  (unless `JARVIS_CORTEX_AGENT_MODE=deterministic`), and falls back to
  deterministic pipelines on failure; `JARVIS_CORTEX_AGENT_MODE=model|cloud`
  makes failure strict. `JARVIS_CORTEX_AGENT_CONFIRM=0` opts out of cloud agent
  calls. External writes still require approval.
- Voice (Whisper/espeak) and embeddings stay independent. Embeddings can be
  local (optional add-on `llama-embedding`/llama-server), authorized cloud
  embedding endpoint, or keyword-only fallback. Embedding and voice model files
  are optional in `xcore setup`.
- Existing local model database/API/CLI/R1 compatibility is preserved; nothing
  was deleted. `local_preferred`/`offline_only` and explicit local model
  registration still work when the add-on is installed.

## Offline deterministic mode and deferred work

When no authorized provider is ready (missing key, cloud off, free-only with no
verified free provider, quota/budget, no network, `offline_only`), Project X
keeps: memory recall, exact facts, graph and keyword retrieval, reminders,
scheduling, calculations, basic device commands, explicit memory storage, local
notifications and predefined workflows. Agent reasoning, research, complex
planning, automatic semantic extraction, AI summarization and complex
conversation are deferred.

The existing durable `jobs` queue provides: TTL expiry (`expire_cloud_jobs`),
cancellation (`cancel_cloud_job`), deduplication of normalized active questions
and idempotency keys, and owner reconfirmation via `JARVIS_CLOUD_POLICY=ask`
(`approve_cloud`) before sending. Queued jobs resume when a provider and network
return. The gateway does not report a deferred job as answered offline.

## Context and privacy

Existing controls preserved: relevant graph subgraph/ranked memory retrieval
paths, bounded recent-turn context (`JARVIS_CLOUD_CONTEXT=recent`), prompt/body
bounds, secret redaction masks, vault exclusion (canary tests), private-tag
exclusion for snapshots, one tool set only for agent jobs, no full memory
database upload, and per-provider daily budgets. Provider-independent memory
stays in canonical `jarvis.db` and `graph.db`; switching providers does not
change identity, history, graph, decisions, relationships, tasks, preferences,
commitments or agent configs. Embedding indexes are versioned separately from
chat models.

## Verification in this pass

Host checks and their exact status are in [TEST_RESULTS.md](TEST_RESULTS.md) and
[RELEASE_READINESS.md](RELEASE_READINESS.md). Checks include: provider routing
unit tests (cloud-first order, free-only excludes unknown/paid, paid excluded
from automatic, gemini alias, cost defaults), `xcore-setup-test.sh` (Groq +
Gemini + optional model files), Cortex reply-parser tests, two-process
`cortex_e2e` (simulated fixture provider), workspace tests/clippy/format/audit,
Android package + `ci/release.sh`, and memory measurement without
`llama-server`. Live cloud provider calls were not executed because no
authorized credentials are available; fixture/mock HTTP server tests are
reported separately from live results.
