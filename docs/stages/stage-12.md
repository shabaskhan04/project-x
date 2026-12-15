# Stage 12: Sync and backup (Supabase)

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 7, 14 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** a restorable backup of **everything** (D9) without trusting the cloud with plaintext by default (S7).

**Deliverables**
- **Supabase schema** (`supabase/migrations/*.sql`): `devices`, `oplog_remote(device_id, seq, ts, tbl, pk, op, payload bytea, nonce bytea, key_id)`, `snapshots(device_id, ts, blob_path, sha256, key_id)`, `commands(id, device_id, kind, args jsonb, state, created_at, result jsonb)`, `heartbeats`. **Row-Level Security**: every row belongs to the owner's auth uid; the device uses a user JWT/refresh token (never the service-role key on the phone).
- **Replicator:** drains `oplog WHERE synced=0` in batches (size and rate bounded for mobile data), encrypts each payload with XChaCha20-Poly1305 (per-record random nonce; key from `Argon2id(passphrase, salt)`, parameters sized for 2 GB RAM, e.g. 32 MB), uploads, marks synced after server ack. Idempotent (`device_id, seq` unique).
- **Snapshots:** periodic compact encrypted snapshot of the whole DB (weekly or on demand) to Supabase Storage, so restore is not a million-op replay.
- **Restore:** `jarvis restore --from supabase` (needs passphrase) downloads the latest snapshot, replays newer ops, verifies counts and vault checksums, and rebuilds indexes and embeddings if the model changed.
- **Restore drill:** `jarvis selftest restore` performs a full backup→wipe→restore cycle against a scratch DB/project and compares exports. **A backup that has not been restored in a test does not count.**
- **Key handling:** the passphrase is never stored on the device in plain text; a derived key may be cached in memory only. Setup prints a **recovery key** once and requires the owner to confirm it was saved. Config `sync.encrypt=false` is permitted (owner's choice), with a warning in `doctor`.
- **Mailbox:** the replicator also polls `commands` (and subscribes to realtime when the connection allows); results are written back. Commands are authenticated by RLS plus a per-command HMAC with a device-held secret, and are allowlisted (`ask`, `remind`, `search`, `status`, `reveal_request`, `sync_now`, …).
- **Dashboard search under encryption:** since the server cannot search encrypted payloads, the dashboard decrypts in the browser (WebCrypto, passphrase entered locally) and searches client-side; an optional plaintext pgvector mirror for **chosen non-sensitive tables** can be enabled (config), never for the vault.
- **Conflict policy:** the primary is the only writer; the dashboard writes only commands. No merge needed in v1.
- **Conflict with D12:** none; D12 concerns on-device storage.

**Acceptance:** local Supabase (docker) in CI; replication under flaky network; duplicate-upload idempotency; RLS tests (another user cannot read or write); encryption tests (server-side data is not plaintext); full restore drill passes with byte-identical export; vault checksum verification after restore; mailbox command allowlist tests.

**Device checks:** upload throughput on mobile data, battery and RAM cost of a large first sync (chunked, resumable, charging-only by default), clock skew handling.

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 13.
