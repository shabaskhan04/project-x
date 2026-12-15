You are implementing Stage {N} of the Jarvis-Core project.

1. Read, in this order: `AGENTS.md`, `docs/PROGRESS.md`, `docs/stages/stage-{N}.md`, then the spec sections that brief names in `docs/spec/JARVIS_CORE_SPEC.md`.
2. Before writing code, reply with a SHORT plan: the crates/files you will touch, the tests you will write first, and any ambiguity (put ambiguities in `docs/QUESTIONS.md` with the safe default you chose).
3. Implement ONLY Stage {N}. Write the acceptance tests first (or alongside), then the code, until `scripts/check.sh` passes.
4. Never put a vault value in a log, prompt, cloud payload, error message or test output. Use the `Secret<T>` wrapper and keep the canary-secret test green.
5. Do not invent facts about the phone. Add anything that needs the real device to `docs/device-checklist.md`.
6. When finished: update `docs/PROGRESS.md` (done, not done, decisions, what the next session must know), record any measurements in `docs/metrics.md`, and give me a summary with the exact commands I should run to verify your work.
7. Do NOT start Stage {N+1}.
