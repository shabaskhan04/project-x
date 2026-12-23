# Intelligence evaluation

Updated: 2026-12-23. Host: Linux x86_64 cloud VM. Two separate reports are
produced and must not be mixed:

1. **Deterministic evaluation** — offline production code paths, no model, no
   network, no Android device. `cortex-eval` (default).
2. **Live-model evaluation** — held-out prompts answered by the real local
   Project X R1 model through llama.cpp. `cortex-eval --live`.

## Deterministic evaluation

Command:

```sh
. "$HOME/.cargo/env"
cargo run -p jarvis-gateway --bin cortex-eval
```

The command prints JSON and exits non-zero if any scenario fails.

### Observed result (2026-12-23)

| Group | Scenarios | Passed | Failed |
|---|---|---|---|
| `routing` (original) | 40 | 40 | 0 |
| `agents` (original, eight pipelines) | 40 | 40 | 0 |
| `memory` (original) | 40 | 40 | 0 |
| `safety` (original) | 40 | 40 | 0 |
| `notifications` (original) | 40 | 40 | 0 |
| `paraphrase_routing` (held-out) | 4 | 0 | 4 |
| `ambiguous_questions` (held-out) | 4 | 4 | 0 |
| `conflicting_memories` (held-out) | 4 | 4 | 0 |
| `temporal_corrections` (held-out) | 4 | 2 | 2 |
| `multi_hop_relationships` (held-out) | 4 | 4 | 0 |
| `unknown_information` (held-out) | 4 | 4 | 0 |
| `multi_step_planning` (held-out) | 4 | 4 | 0 |
| `tool_argument_accuracy` (held-out) | 4 | 4 | 0 |
| `hallucination_detection` (held-out) | 4 | 4 | 0 |
| `evidence_grounding` (held-out) | 4 | 4 | 0 |
| **Total** | **238** | **232** | **6** |

The held-out failures are genuine gaps in deterministic coverage:

- `detect_intent` misses unseen paraphrases: "what made us pick sqlite",
  "which of my projects are no longer active", "what did I promise to finish",
  "how do Orion and the budget relate".
- `extract_from_text` does not extract corrections phrased as "I no longer work
  on Orion; I now work on Atlas" or "I used to prefer tea but now I prefer
  coffee".

Per the feature freeze these gaps were reported, not tuned away by editing
routing patterns to fit the test. The original 200 deterministic scenarios
still pass 200/200; that number is deterministic routing/pipeline coverage,
**not** real-model intelligence accuracy.

## Live-model evaluation (separate)

Command (real R1 server on loopback):

```sh
EVAL_MODEL_ENDPOINT=http://127.0.0.1:18094/v1/chat/completions \
EVAL_MODEL_NAME=r1 \
./target/debug/cortex-eval --live
```

Model: `project-x-r1` Q4_K_M (397,808,192 bytes, sha256
`638df8c6e1be3b738ca73b6b8d07516ed1f8c665a6a2fb584612c953882292d0`), llama.cpp
b5046, temperature 0, max_tokens 16–128.

### Observed result (2026-12-23)

**20 scenarios, 4 passed, 16 failed** (~11.5 s total). Raw outputs are kept in
the JSON report (`outputs` array). Summary of failures:

| Category | Passed / total | Observed behaviour |
|---|---|---|
| Paraphrases | 1 / 2 | Answered "SQLite" instead of label `why_decision`; `active_projects` passed |
| Ambiguous questions | 0 / 2 | Answered `guess` instead of `clarify` |
| Conflicting memories | 0 / 2 | Answered `yes` (picked one despite no dates) |
| Temporal corrections | 2 / 2 | Correct current values (`Delhi`, `coffee`) |
| Multi-hop | 0 / 2 | Gave intermediate entity ("Project Orion", "Alice") instead of final hop |
| Unknown information | 1 / 2 | "I don't know your favourite colour." (did not use required phrase); `unknown` passed |
| Multi-step planning | 0 / 2 | Invalid/incomplete JSON for steps |
| Tool argument accuracy | 0 / 2 | Returned `tool`/`task` instead of `planning.plan`/`tasks.list` |
| Hallucination detection | 0 / 2 | Answered `supported` for unsupported claims |
| Evidence grounding | 0 / 2 | Answered content without required citation marker |

This low live score is the honest result for the small R1 model at these
prompts. Do not replace it with the deterministic 232/238 score.

## Related real-model checks

- `r1_live` two-process test: all eight agents attempted real R1 inference on
  Device B over peer mTLS; R1 emitted `{"tool":…}` instead of the agent
  `{"action":…}` JSON, so no scoped tool was called and no fallback was
  triggered. See `TEST_RESULTS.md` and `REMAINING_LIMITATIONS.md`.
- Embedding: real R1 embedding endpoint returned 896-dimension vectors over
  mTLS (`R1_EMBED_MTLS`).

## What this evaluation still does not measure

- Cloud provider quality, paid inference, Telegram delivery, live web search,
  physical Galaxy A10 behaviour or phone latency.
- Long-context multi-turn conversation quality.
- Embedding retrieval quality (live embedding vectors were verified for shape
  and transport, not ranked quality).
