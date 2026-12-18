# Linux-to-Galaxy A10 Migration

Use this procedure when you have tested Project-X on the Linux laptop and the
Galaxy A10 is ready to become authoritative. The migration bundle contains
approved personal data only. It is a private JSON file, not an encrypted
backup: keep it mode 600, transfer it directly (for example `adb push` to a
root-only path), and delete both copies after import.

## What is preserved

- Original messages, chunks/sources and personal memory text.
- Typed facts, corrections and conflict history (revision chains validated on
  import).
- Decisions, reasons, source labels, timestamps and superseded history.
- Reminders and scheduled-item records.
- Task rows and event history, including finished/failed/cancelled results.
- Approved reference pack entries, embedding metadata and embedding vectors.
- Fact-conflict rows and personal context records.

## What is deliberately not copied

- Vault entries, vault names, vault encryption material and any values.
- API keys, OAuth tokens, Telegram bot tokens, Supabase keys and backup
  encryption keys.
- Device-bound permissions, paired Telegram chats, dashboard sessions, worker
  identities, worker leases and outbox/job queues.

Reauthorize these securely on the A10 with fresh credentials. Do not copy a
credentials file or encryption key through chat, Telegram or shared storage.

## Export on Linux

```bash
xcore backup                       # private backup first
xcore migrate-export > migration.json
chmod 600 migration.json
```

The command runs through the gateway's local-only socket (`/local/migrate/export`)
and refuses to include any text containing a vault secret. It works with the
gateway stopped or running (the launcher starts it if needed).

Check the bundle shape without printing personal content:

```bash
python3 - <<'PY'
import json
d = json.load(open("migration.json"))
print(d["version"], d["kind"], d["schema_version"])
print("tables:", len(d["tables"]))
assert "vault" not in d["tables"] and "outbox" not in d["tables"]
PY
```

## Install the A10 and import

1. Install the matching A10 package and start the gateway once so a fresh,
   empty database reaches the current schema (see `docs/A10_DEPLOYMENT.md`).
2. Transfer `migration.json` privately to the phone.
3. Run the import on the A10:

   ```bash
   adb shell 'su -c "/data/adb/project-x/jarvis migrate-import /data/local/tmp/migration.json"'
   ```

   Or from an extracted package/shell in the private data directory:
   `cd /data/adb/project-x && ./jarvis migrate-import /path/migration.json`.

4. Verify recall and history on the A10:

   ```bash
   adb shell 'su -c "/data/adb/project-x/jarvis status"'
   adb shell 'su -c "/data/adb/project-x/jarvis tasks"'
   adb shell 'su -c "/data/adb/project-x/jarvis memory search dentist"'
   adb shell 'su -c "/data/adb/project-x/jarvis decisions"'
   ```

   Confirm decisions, reasons, original timestamps/source and facts are present.

5. Delete the temporary transfer copy on both hosts.

Import is refused unless the target personal tables are empty and the schema
version matches. Re-running it is safe in the sense that it fails without
partial import.

## Pending work, reminders and duplicate prevention

Migration is intentionally conservative:

- Reminders that were `pending` on Linux are stored with state `migrated`.
  They are visible as history and never fire on the A10.
- Recurring schedules are imported disabled (`enabled=0`) so the morning brief
  or other jobs cannot fire twice.
- Tasks not in a terminal state (`done`, `failed`, `cancelled`) are imported as
  `cancelled`, their approval digest and retry time are cleared, and pending
  payloads are removed. Their task events and titles stay as history.
- Outbox messages and cloud/local job queues are not exported at all. No old
  external write or message can run on the A10.
- Vault and credentials are absent; the A10 starts with no inherited secrets.

Re-create any reminder, schedule or task you still want after import. This
prevents duplicate reminders and duplicate calendar/email writes.

## After migration: A10 authoritative, laptop optional coding worker

Once verification passes, treat the A10 as the single source of truth. Do not
keep editing the laptop database as a second owner brain. The laptop can join
as an optional coding worker (optional; can be set up later):

1. On the A10, create a fresh worker token (dashboard or `jarvis token new
   --scope worker`) and pair/register the laptop as a new worker name.
2. On the laptop, configure the worker gateway URL/token and approved
   repository paths, then start the worker daemon. The laptop no longer owns
   personal memory or task state.
3. Revoke the old laptop owner/dashboard tokens you no longer use. Old laptop
   worker leases are not migrated and cannot be resumed.

## Rollback

Keep the Linux `jarvis.db` or `xcore backup` untouched until the A10 has passed
its verification checklist. If migration fails, fix the A10 install and import
again into a fresh A10 database. To return to Linux temporarily, stop the A10
service and restore the Linux backup/data directory; do not merge two
divergent databases. Never restore credentials from untrusted media.

## Rehearsal evidence

The automated storage test
`migration::tests::migration_between_independent_databases_sanitizes_pending_work`
runs the bundle between two independent databases and checks facts/corrections,
decision history, reminders/schedules neutralization, task history/cancellation,
embedding-preserving tables and refusal of a second import. A host rehearsal
between two independent temp `XCORE_HOME` installs is recorded in
`docs/PROGRESS.md`.
