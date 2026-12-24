# Provider Configuration (BYOK)

Project X supports unrestricted owner-controlled Bring Your Own Key
configuration. There is no mandatory free-only restriction. Owners may
configure free, paid, private, self-hosted or custom OpenAI-compatible
providers.

## Supported provider kinds

`groq`, `gemini`/`google`, `openrouter`, `openai`, `anthropic`, `cerebras`,
`xai`, `custom`, `local` (optional local inference add-on). New kinds can be
added through the existing `default_profile` / `KINDS` extension point.

## Cost class and limits

Each provider row has a `cost` class: `local`, `free`, `paid` or `unknown`.
A key format or provider name never proves free or paid entitlement; every
cloud kind defaults to `unknown` until the owner sets the class explicitly.

Owner-controlled options:

- Provider selection and fallback chain
- API keys (sealed in `gateway.db`, never returned by any route)
- Model selection; manual model IDs allowed when discovery is incomplete
- Cost policy / routing mode: `automatic` (cloud-first), `cloud_preferred`,
  `local_preferred`, `offline_only`, `manual`, `cost_optimized`,
  `quality_optimized`, `free_only`
- Daily token limit, daily cost limit and per-call cost limit. Setting a limit
  to `0` means unlimited; usage accounting still runs.
- Role overrides: `simple`, `conversation`, `reasoning`, `tools`, `coding`,
  plus embeddings/STT/TTS settings.
- Optional automatic provider rotation within the authorized chain
  (`automatic`/`cloud_preferred`).

Monthly spending limits are not implemented in V1; daily token/cost and
per-call limits are optional. This is listed in
[REMAINING_LIMITATIONS.md](REMAINING_LIMITATIONS.md).

Only display estimated monetary costs when reliable pricing is known. The
current UI shows usage counters and configured limits, not invented prices.

## Dashboard: Settings -> Providers / Routing / Models

- **Providers** adds a provider with name, kind, model, endpoint, cost class,
  optional limits and sealed API key. Keys are sent once and never shown again.
- **Routing** selects the mode and per-role provider/model overrides.
- **Embeddings** configures an optional separate embedding provider (offline
  or cloud) and indexes; changing it never deletes stored memory.
- **Local models** registers optional llama.cpp endpoints. R1/GGUF is never
  required and never started automatically for cloud-first chat.

## CLI

```sh
xcore providers
xcore providers add groq groq llama-3.3-70b-versatile --key   # key from stdin
xcore providers enable groq
xcore providers test groq
xcore routing set automatic --role reasoning=groq:llama-3.3-70b-versatile
xcore models
xcore verify-cloud
xcore verify-cloud --authorize --provider groq
```

The dashboard sends `POST /v1/providers`; the gateway seals keys using
`gateway.key` (mode 600) and never echoes them. The CLI reads secrets from
stdin when not a terminal.

## Legacy environment profile

`xcore.sh setup` and the setup wizard's Primary path still write the existing
env profile (`JARVIS_CLOUD_PROFILE`, `JARVIS_CLOUD_KEY`, `JARVIS_CLOUD_MODEL`,
`JARVIS_CLOUD_URL`, `JARVIS_CLOUD_POLICY`). The managed provider manager is
authoritative when it has an enabled provider; the env profile is used when no
managed provider is configured. Optional role model overrides use
`JARVIS_CLOUD_MODEL_<ROLE>` (for example `JARVIS_CLOUD_MODEL_REASONING`).

## Unauthorized fallback and secret safety

- Provider selection and fallback always pass authorization checks. A disabled
  provider, missing key, disallowed cost class under `free_only`, or absent
  chain member is skipped; an unauthorized provider is never silently chosen.
- `offline_only` disables cloud providers even when keys exist.
- Vault values, canary secrets and sensitive prompts are blocked before any
  outbound call; test fixtures verify no secret reaches a provider.
- Ambiguous network failures are never retried on another provider because the
  request may already have run and be billable.
- Unknown tool/agent jobs stay non-streaming so complete structured actions
  validate before execution.

## Verification utility

`xcore verify-cloud` (also `jarvis verify-cloud` inside the data directory)
prints a JSON report with per-check statuses:

- Always: authentication and model discovery/availability using the models
  endpoint; routing/fallback chain authorization; usage accounting tables.
- With explicit `--authorize`: synthetic conversation, structured JSON output,
  tool calling (tool is never executed), incremental streaming, embeddings
  when a cloud embedding provider is configured, and rate-limit observation.
- Never prints API keys; does not retry on 429 or uncertain failures.

Live tests require owner credentials and owner authorization. In this release
environment no live provider calls were made; see
[FINAL_RELEASE_REPORT.md](FINAL_RELEASE_REPORT.md).
