# Stage 01 storage

Build with `cargo build --bin jarvis`. Run in a private directory with umask 077. The CLI opens or creates `./jarvis.db`. Existing files with group or world permissions are rejected. Use only trusted local database files.

- `jarvis snapshot NEW_PATH` creates a full SQLite copy including the vault. Keep it private and discard incomplete copies if the command fails. To restore, stop all writers and put a verified copy in a fresh private directory as jarvis.db. Never reuse old WAL or SHM files.
- `jarvis export > memory.json` writes deterministic version 1 JSON with positional rows in migration column order. It includes messages, sources, chunks, facts, reminders, schedules, jobs, outbox and packs. It excludes vault, metadata, nodes and sync state. Protect personal data in this file.
- `jarvis import < memory.json` restores a trusted export into empty portable tables. Check pending jobs and deliveries before resuming workers. Archives are capped at 16 MiB and SQLite rows at 1 MiB.
- **`jarvis purge` deletes the vault as well as portable data, nodes and metadata. JSON cannot restore the vault.** Take a private snapshot first. Audit IDs and deletion records remain. Logical deletion cannot guarantee forensic erasure from storage, WAL or existing backups.
- `jarvis forget fact SUBJECT KEY` removes all revisions and messages containing the supplied subject or historical values. This can remove unrelated messages containing short terms. `jarvis forget chunk TEXT` matches the exact chunk and scrubs messages containing its normalised text. `jarvis forget vault LABEL` accepts an exact label or alias and scrubs messages mentioning those names. Use the library for sensitive arguments since command lines can be visible to other processes.

Callers classify requests before persistence. Pass only Message::Sensitive for vault and forget commands. Never give raw commands or secrets to ordinary text APIs. Vault input uses Secret and has no CLI value argument. Normalisation lowercases and collapses whitespace. The initial synonym table maps “my brother” to “brother” and “colour” to “color”. History returns the latest 100 revisions oldest first. Only validated rules or extractors may call fact.

SQLite owns WAL, transaction timestamps for oplog and FTS maintenance. The storage crate isolates bundled rusqlite for consistent FTS5/trigram support, sha2 for integrity and deduplication, and serde_json for portable archives. The Stage 00 binaries do not link these dependencies. The license exception covers only foldhash, a transitive hash table dependency.
