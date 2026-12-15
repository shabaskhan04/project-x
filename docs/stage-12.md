# Stage 12 backup and recovery

Use the gateway build of jarvis. Deploy the migration to a dedicated Supabase project. Use one primary writer and a fresh random device UUID per database lineage. Keep the project URL, account, device ID and recovery key together offline. Use an authenticated user's short-lived access token. Renew externally when expired. Never install the service role key.

Run `jarvis sync setup` on a private terminal. Store its one-time random key offline and type SAVED. Inject it at invocation as JARVIS_RECOVERY along with SUPABASE_URL (HTTPS), SUPABASE_ANON_KEY, SUPABASE_TOKEN and JARVIS_DEVICE. Use a private launcher, avoid shell history, unset credentials after use and do not persist the passphrase. The device UUID supplies a domain-separated public salt. Reusing a device ID for a new database or changing the key in place is unsupported.

* Run `jarvis sync PATH` periodically. Each invocation is bounded by work available in its read snapshot. The first sync and the first sync after seven days publish a full manifest. `jarvis snapshot PATH` forces one. Android full backups require a positive charging or full battery probe. Unknown state defers work.
* Run `JARVIS_DB=fresh.db jarvis restore --from supabase` with a fresh target. The default is jarvis.db. Restore creates schema and indexes, applies the latest full manifest plus changed tables, checks the ordered newer journal, row counts and all vault hashes before commit. Set JARVIS_EMBED_MODEL to use the existing loopback embedding client on port 8081. Re-embedding runs after commit and can fail independently. Without a model the stored vectors remain.
* Run `jarvis selftest restore` with a separate scratch device ID. It refuses a published lineage, uses a fresh in-memory database with a random vault fixture, drops it, then verifies export and exact vault recovery. Delete scratch data by retiring the disposable project.
* To enable mailbox polling provide a separate high-entropy JARVIS_MAIL_KEY. Use `jarvis mail UUID status` or `jarvis mail UUID snapshot` with a fresh command UUID. Sync briefly waits for a Realtime notification when idle and polls even on socket failure. Only authenticated ciphertext with an HMAC over UUID and body can request work. Results are online, accepted or rejected. Accepted records a request, not successful backup completion. Claims are at most once. Retry interrupted requests with a fresh UUID.

## Format and privacy

Argon2id uses 32 MiB, three passes and one lane. XChaCha20-Poly1305 uses independent random 24-byte nonces. The journal exposes operation metadata and binds it to sealed payloads. SQLite triggers record only IDs. Encrypted logical table blocks carry the resulting row images including deletes, untracked tables and sequences. Each incremental manifest is relative to the last full one. Restore applies final images once and validates every intervening operation against the restored journal. No model handles vault contents.

Blocks use keyed content IDs and private Storage. Uploads check existing objects on retry. A manifest is published after its blocks and journal batches succeed. Only then are local rows acknowledged. Sync scans the database and can hold a WAL reader for the duration. It does not prune remote history. Previously backed-up deleted data remains recoverable. Retire the project to remove historical copies. This version does not detect malicious rollback of the entire remote history.

## Search

Run `npm --prefix web ci --ignore-scripts` and `python3 -m http.server 8099 --bind 127.0.0.1 --directory web` on a laptop. Open http://127.0.0.1:8099 and enter credentials locally. The browser decrypts the manifests and chunk blocks and displays up to 50 text matches. Only trust locally served code.

JARVIS_CONFIG may point to a TOML file. Sync is invoked explicitly. Example for an optional public mirror follows.

```toml
[sync]
enabled = true
encrypt = false
plaintext_tables = ["pack_entries"]
```

With encrypt false the default mirror is pack_entries. Explicit plaintext_tables enables the listed mirror even with encrypted backup. Only pack_entries and chunks are allowed. Choose only tables whose complete contents are safe to disclose. The server receives text and available quantized vectors for up to 500 recent rows per selected table within 512 KiB. Known vault matches are excluded. Doctor warns when enabled. Remove the setting and sync successfully to clear the current mirror. Keep encryption for all private backups.

## Local acceptance

Use a fresh disposable project with Docker and Node 22 or newer. Run from the repository root.

```sh
scripts/check.sh
cargo build --locked -p jarvis-gateway --bin jarvis
npm --prefix web ci --ignore-scripts
scratch=$(mktemp -d)
cp -r supabase "$scratch/"
(cd "$scratch" && npx --yes supabase@2.76.15 init && npx --yes supabase@2.76.15 start -x studio,imgproxy,edge-runtime,logflare,vector,supavisor,inbucket,postgres-meta >/dev/null)
export ANON_KEY=$(cd "$scratch" && npx --yes supabase@2.76.15 status -o env | sed -n 's/^ANON_KEY="\(.*\)"$/\1/p')
python3 ci/backup.py
(cd "$scratch" && npx --yes supabase@2.76.15 stop --no-backup)
```

RustCrypto provides the required AEAD and KDF. Ring, base64, faster-hex and TOML reuse workspace dependencies. Tungstenite adds bounded WebSocket messages using the existing rustls stack. Noble runs only on the laptop.
