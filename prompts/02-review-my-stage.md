Act as a strict reviewer for Stage {N}. Do not write new features.

1. Read `AGENTS.md`, `docs/stages/stage-{N}.md`, and the relevant spec sections.
2. Compare the implementation against EVERY deliverable and acceptance test in the brief. Produce a table: requirement | implemented? | tested? | notes.
3. Hunt specifically for: vault values reaching logs/prompts/cloud; model output being trusted without validation; unbounded buffers; `unwrap` on external input; missing timeouts; missing transaction boundaries; time/process/network not going through traits; dependencies that are heavier than needed.
4. List bugs by severity, each with a file/line and a minimal fix. Then fix only the critical and high ones, with tests, and rerun `scripts/check.sh`.
5. Update `docs/PROGRESS.md`.
