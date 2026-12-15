Run a security audit of the whole repository as it stands. Do not add features.

Check and report with evidence (file/line):
1. Can any vault value reach: logs, traces, the `messages` table, `oplog` plain text (non-vault rows), prompts, cloud request bodies, notifications, error strings, `Debug` output, crash dumps?
2. Are all external inputs validated (Telegram updates, HTTP bodies, MCP messages, Opus/OGG files, time phrases, JSON from models)?
3. Is every model output validated before any action? Can retrieved text or tool output trigger a privileged action?
4. Are tokens/PINs hashed (Argon2id) and compared in constant time? Are there rate limits and lockouts?
5. Do all outbound HTTP calls have timeouts, size limits and certificate validation with bundled roots?
6. Sandbox escapes for the coding-agent runner (path traversal, symlinks, command allowlist).
7. Dependency risk: list new or heavy dependencies and why they are needed.
Then fix every critical/high finding with a regression test, run `scripts/check.sh`, and update `docs/PROGRESS.md`.
