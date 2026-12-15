# Project-X provider profiles

Cloud use stays off until you enable it. Profiles only fill in the API format
and HTTPS endpoint. You must still supply `JARVIS_CLOUD_KEY` and
`JARVIS_CLOUD_MODEL`. An API key does not prove that usage is free. Confirm a
zero-cost entitlement with no metered overage before you enable a profile. No
profile upgrades automatically or falls back to a paid model.

Set `JARVIS_CLOUD_PROFILE` to one of these names:

| Profile | API format | Endpoint |
| --- | --- | --- |
| `groq` | OpenAI-compatible chat completions | `https://api.groq.com/openai/v1/chat/completions` |
| `openai` | OpenAI chat completions | `https://api.openai.com/v1/chat/completions` |
| `anthropic` | Anthropic messages | `https://api.anthropic.com/v1/messages` |
| `xai` | OpenAI-compatible chat completions | `https://api.x.ai/v1/chat/completions` |
| `cerebras` | OpenAI-compatible chat completions | `https://api.cerebras.ai/v1/chat/completions` |

`JARVIS_CLOUD_API` and `JARVIS_CLOUD_URL` can override the profile. Any other
HTTPS OpenAI-compatible or Anthropic-compatible endpoint can be configured
directly with `JARVIS_CLOUD_API` plus `JARVIS_CLOUD_URL`, without a profile.
All profiles still need the existing `JARVIS_CLOUD_POLICY`, limits, probes and
`jarvis cloud on` switch from [Stage 08](stage-08.md). Keep keys in private
process configuration, not in shell history or the repository.

## Coding worker backend

The Linux worker in [tools/worker](../tools/worker/README.md) accepts an
optional coding backend. OpenCode is one supported backend:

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

Online embeddings are optional. Keep API and local vectors in separate model
or version indexes, and do not make embeddings or Supabase necessary to read
memory. Local text search remains the fallback when either is absent.
