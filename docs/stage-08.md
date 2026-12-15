# Stage 08 cloud worker

Run one gateway in its private data directory. Both a configured policy and a local enable flag are required. A fresh database starts disabled. The existing offline brain enqueues unanswered questions as `cloud_qa`. The worker only accepts those jobs and explicit agent tasks. It never loads conversation history or injects vault or retrieval results. Stage 07 STT and TTS traits are reused. Microphone and private speech stay local.

## Configuration

Set these environment variables for `jarvis serve` using private process configuration. Keep credentials out of command arguments and shell history.

| Variable with prefix `JARVIS_CLOUD_` | Meaning |
| --- | --- |
| POLICY | `never` by default, `ask` for one approved job at a time, or `always` for eligible queued tasks |
| API, URL, MODEL | `openai` or `anthropic`, full HTTPS chat completions or messages URL, provider model name |
| PROFILE | Optional named preset for API and URL: `groq`, `openai`, `anthropic`, `xai` or `cerebras`. See [providers.md](providers.md). KEY and MODEL are still required. |
| KEY | Provider credential, separate from the owner vault |
| PROBE_A, PROBE_B | Distinct HTTPS endpoints expected to serve HTTP 204 |
| TIMEOUT_MS | Positive per-request timeout, further limited by the task deadline |
| TOKENS, MICROS | Positive daily token and cost limits, cost in millionths of a currency unit |
| CALL_MICROS | Maximum cost per request for the selected model, including all provider fees |
| PRIVATE | Optional newline-separated, case-sensitive literal phrases to mask, up to 64 |

The monitor probes both targets every 30 seconds plus processing time. One valid 204 suffices. Two consecutive changed samples trigger an event. Redirects are disabled. TLS uses the workspace ureq rustls configuration with bundled roots.

Use these commands from the same directory as the daemon.

- `jarvis cloud on` enables processing including old queued questions. Review the queue before enabling automatic processing.
- `jarvis cloud approve 42` selects queued job 42. Approval clears on completion or when changing the switch.
- `jarvis cloud off` disables future probes and sends. Already transmitted requests cannot be recalled.
- `jarvis cloud agent task-key "Write a greeting" 12 15` queues a public task with optional read-only snapshots of up to two selected public chunk IDs. Reuse the same key to deduplicate. Use public arguments only.
- `jarvis cloud result 42` prints a completed local result as a JSON string. Check job states with the existing brain command `jobs`.

## Data and delivery

Any vault match blocks the entire job. Mark a private request with `[private]` to block it. Configured phrases, whitespace-delimited strings containing digits and common API token formats are masked. Placeholders are restored locally. This deliberately masks ordinary numbers too. Literal matching cannot identify arbitrary unmarked personal data. Use ask mode for mixed queues.

The worker reserves serialized input bytes plus 1,024 tokens for protocol overhead and completion (512 generated tokens maximum) and CALL_MICROS per attempt. This is conservative accounting, not a provider invoice. Configure an upper bound appropriate for the model. Reservations persist across restarts, reset on the next UTC day, and reject clock rollback. Three consecutive provider failures open a 60-second circuit. Only HTTP 429 retries automatically, with exponential delay and jitter. Missing responses and interrupted running jobs become `unknown`. Check the provider before deliberately submitting a new job.

Each terminal result commits alongside one keyed notification. Android receives at most 512 preview characters under a stable tag. A failed post leaves the result queued. Replacement by tag depends on the platform. Full results remain local. Treat answers and generated code as untrusted.

## Agent limits

Each job starts with an empty in-memory directory. The only commands are built-in `ls` and `wc` (total byte count). No shell, links, nested paths or host filesystem access. Snapshot names are `chunk0` and `chunk1`. The workspace allows eight writable files, 2 KiB each, 4 KiB total, plus up to two 2 KiB snapshots. The serialized job must fit 4 KiB. Six turns, 60 seconds, 32,768 reserved tokens, 4 KiB transcript and 16 KiB result are hard limits. The result contains the answer, tool transcript and additions relative to the empty workspace. Nothing is applied to a checkout.
