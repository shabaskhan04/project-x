# Project-X owner pre-test on Linux (alpha)

Use this guide to test the complete Project-X flow on a Linux laptop before
the A10 arrives. Run every step with synthetic data only. A pass here is
**host evidence**, not an A10 result. Do not mark any phone item as passed.

The short version starts here:

```bash
bash scripts/pretest-linux.sh
```

For a full one-command bootstrap (tools, NDK, build, X configuration and
optional checks), run `bash scripts/setup-all.sh`. The pretest script below
additionally runs the alpha checks before launching X.

This one script installs the tools, sets up the Android NDK, runs the automated
checks, prepares the private `$XCORE_HOME` test directory, and starts X. The
setup prompts cover every required service: Groq cloud, Telegram, Supabase
dashboard, backup and sync with relay, embeddings (GGUF path or loopback URL),
voice, `mcp.json`, Google OAuth client, LAN IPv4 and laptop tools. Setup turns
them on where it can: it starts `llama-server --embedding` and activates the
index, copies `mcp.json`, resumes the morning brief, and starts the dashboard
preview by default. After start, setup checks the cloud switch,
`jarvis google accounts` (active account with refresh access),
`jarvis mcp list` for each usable server, `jarvis nodes`, Telegram `getMe`,
Supabase auth settings and the dashboard gateway token, Supabase
`backup_owner` for backup and relay, voice tools plus `jarvis voice status`,
and the LAN interface plus gateway listener. It reports these services as set
up only when the checks pass. Press Enter at a prompt to stay offline and add
the service later with `xcore setup`. At the end, setup lists required
services still missing and lets you continue in offline mode. The full setup
also requires the second A10; setup reports it paired only when `jarvis nodes`
lists a node, and the build is not wired into chat yet. A local chat model is
optional and not needed. The Linux coding worker is optional and can be set up
later. In chat, `/status`, `/tasks`, `/reminders`, `/nodes`, `/jobs` and
`/doctor` print plain text, not raw JSON. Type `/exit` after the chat opens. Then use the sections below to test launch,
connection, memory, vault, reminders, tasks, restart, HTTP, the dashboard, the
worker and Telegram. The manual steps below do the same work one part at a
time.

---

## Test record

| Field | Value |
| --- | --- |
| Date | |
| Tester | |
| Commit / build | `git rev-parse --short HEAD` |
| Linux distribution and version | |
| Rust version (`rustc --version`) | |
| Result | Pass / Fail / Blocked |

Legend: `[ ]` not run, `[x]` passed, `[!]` failed or blocked. If a step fails,
write the exact command, output and machine state. Do not tick the box.

**Safety rules**

- Use synthetic values only. Never use real passwords, codes, keys or private
  notes during the alpha pre-test.
- Keep tokens, PINs and recovery keys in a private file with mode `600`.
  Never paste them into chat, shell arguments, commits or logs.
- Keep the gateway directory private (`chmod 700`). The local socket grants
  owner privileges.
- Cloud is required in the full setup. For the offline alpha flow, press Enter
  at the Groq prompt and keep cloud off until you intentionally test a free
  provider entitlement.
- A host pass does not prove phone behaviour. Phone checks stay in
  [runbook-a10-jan9.md](runbook-a10-jan9.md) and
  [device-checklist.md](device-checklist.md).

---

## 1. Prepare the Linux machine

### 1.1 Install tools

```bash
bash scripts/setup-linux.sh
command -v cargo >/dev/null || . "$HOME/.cargo/env"
bash scripts/setup-ndk.sh
```

On Omarchy the setup script installs missing packages only and skips the direct
`pacman -Syu` upgrade, which Omarchy blocks. Run `omarchy update` separately if
packages need updating. `setup-ndk.sh` saves the NDK exports to `~/.bashrc`;
open a new shell, or run the two export lines it prints.

Expected: the scripts finish, `cargo --version` works, and
`ANDROID_NDK_HOME` is set after loading the shell. Install Node 22 or newer for
the dashboard. `ffmpeg` with `libopus` is needed only for voice tests.

- [ ] Linux setup finished.
- [ ] `rustc --version` and `cargo --version` print values.
- [ ] `node --version` shows 22 or newer (needed for the dashboard section).
- [ ] `echo "$ANDROID_NDK_HOME"` prints a path (needed for phone packaging).

### 1.2 Run the automated checks

From the repository root:

```bash
bash scripts/check.sh
cargo test -p jarvis-gateway --lib offline_acceptance_scenario -- --nocapture
python3 -m unittest tools/worker/test_worker.py
```

Expected: all commands exit with code 0. `scripts/check.sh` ends with
`ALL CHECKS PASSED` and `no leaks found`. The offline scenario test reports
`1 passed`. The worker unit tests report `OK`.

Note: the Rust build and tests need about 3 GB of free disk space. If a command
reports `No space left on device`, free space (for example with `cargo clean`)
and run the commands again.

- [ ] `scripts/check.sh` passed.
- [ ] Offline acceptance scenario test passed.
- [ ] Worker unit tests passed.

### 1.3 Use a private alpha working directory

Keep this test separate from any existing data:

```bash
export XCORE_HOME="$HOME/.local/share/project-x-alpha"
mkdir -p "$XCORE_HOME"
chmod 700 "$XCORE_HOME"
```

The `xcore` launcher remembers the directory used during setup. You can set
`XCORE_HOME` in a terminal to use a different directory for that session.

- [ ] `XCORE_HOME` points to a private test directory.

---

## 2. Launch X on Linux

### 2.1 One-command launch (offline)

From the repository root:

```bash
bash xcore.sh
```

The setup prompts cover every required service: Groq cloud, Telegram,
Supabase dashboard, backup and sync with relay, embeddings (GGUF path or
loopback URL), voice, `mcp.json`, Google OAuth client, LAN IPv4 and laptop
tools. Setup turns them on where it can: it writes `$XCORE_HOME/env.sh` with
mode `600`, starts the local embedding server and activates the index, copies
`mcp.json`, resumes the morning brief, and starts the dashboard preview by
default. After start, setup checks the cloud switch, `jarvis google accounts`
(active account with refresh access), `jarvis mcp list` for each usable server,
`jarvis nodes`, Telegram `getMe`, Supabase auth settings and the dashboard
gateway token, Supabase `backup_owner` for backup and relay, voice tools plus
`jarvis voice status`, and the LAN interface plus gateway listener. It reports
these services as set up only when the checks pass. Press Enter at a prompt to stay offline and add the service later with
`xcore setup`. At the end, setup lists required services still missing and lets
you continue in offline mode. The full setup also requires the second A10;
setup reports it paired only when `jarvis nodes` lists a node, and the build is
not wired into chat yet. A local chat model is optional and not needed; the
Linux coding worker is optional and can be set up later. The script builds the
gateway, starts it in the background and installs `~/.local/bin/xcore`. It then
opens the interactive chat. Type `/exit` to leave it.

Verify the private settings file:

```bash
ls -l "$XCORE_HOME/env.sh"
```

Expected: mode is `-rw-------` and the owner is you. If X reports
`503 Service Unavailable`, read the step line above it: it names the failed
step and gives a hint. If port 8765 is busy, `xcore.sh` uses the next free port,
saves `JARVIS_PORT` in `$XCORE_HOME/env.sh`, and updates
`JARVIS_GATEWAY_URL` in `dashboard/.env.local`; use that port in the HTTP and
dashboard steps. If the step is opening the database, check free disk space
with `df -h`.

- [ ] `xcore.sh` finished without errors.
- [ ] `env.sh` has mode `600`.
- [ ] The script reported X running in the background.

### 2.2 Connect with the launcher

Open a new terminal and load the launcher path if needed. The launcher uses the
directory from setup (`$XCORE_HOME` is optional here):

```bash
export PATH="$HOME/.local/bin:$PATH"
xcore status
xcore chat "calculate 24 * 7"
xcore chat "hello"
```

Expected: `status` shows `ready` and `models` shows `offline`. The calculation
reply is `168`. The greeting gets a short reply. The offline rules path does
not need a network connection.

```bash
xcore
```

Expected: interactive chat opens. Try `hello` and a calculation. Type `/exit`
to close it. Commands inside the chat are `/status`, `/tasks`, `/reminders`,
`/doctor`, `/help` and `/exit`.

```bash
xcore stop
xcore status
xcore restart
xcore status
```

Expected: after `stop`, `status` fails to connect. After `restart`, `status`
shows `ready` again.

- [ ] `xcore status` shows `ready` and `offline`.
- [ ] Offline calculation returned `168`.
- [ ] Interactive chat worked and `/exit` closed it.
- [ ] `stop` and `restart` worked.

### 2.3 Connect the CLI directly

The CLI uses `jarvis.sock` in the gateway working directory. The xcore wrapper
changes to that directory for you. For direct access:

```bash
bin="$PWD/target/debug/jarvis"
cd "$XCORE_HOME"
"$bin" status
"$bin" doctor
"$bin" selftest
```

Expected: `status` shows `ready`, `doctor` prints a probe list, and `selftest`
passes the database check. Run all other direct CLI commands from
`$XCORE_HOME`.

- [ ] Direct CLI `status`, `doctor` and `selftest` worked.

---

## 3. Complete local flow (offline)

Run these from any terminal while the gateway is running. `xcore` forwards each
command to the gateway in `$XCORE_HOME`.

### 3.1 Memory, provenance and correction

```bash
xcore chat "remember that my dentist appointment is on Friday at 10:00"
xcore chat "where did you learn my dentist appointment"
xcore memory search dentist
xcore chat "correct my dentist appointment to Monday at 11:00"
xcore memory search dentist
```

Expected: the fact is saved with a source and time. Provenance cites the
original statement. The correction replaces the live value, and the old value
stays in history.

- [ ] Fact saved with a source and time.
- [ ] Search found the fact.
- [ ] Provenance cited the original statement.
- [ ] Correction replaced the live value.

### 3.2 Decisions

```bash
xcore chat "why did I decide to use Rust"
xcore chat "I decided to use Rust because it is memory safe"
xcore chat "why did I decide to use Rust"
```

Expected: X does not invent a missing decision. After you state it, the "why"
question returns the choice, reason and source.

- [ ] Missing decision was not invented.
- [ ] Stored decision returned with its reason.

### 3.3 Vault (synthetic value only)

If X asks for a PIN, set one first with protected stdin:

```bash
read -rs -p 'New PIN: ' PIN; echo
printf '%s\n' "$PIN" | xcore pair
unset PIN
```

Store and reveal a synthetic value:

```bash
printf 'synthetic-lock-code\n' | xcore vault put test-locker
xcore vault list
read -rs -p 'PIN for reveal: ' PIN; echo
printf '%s\n' "$PIN" | xcore vault get test-locker --confirm
unset PIN
```

Enter the PIN privately at the reveal prompt. Do not put a real secret in this
test.

Expected: `vault list` shows the label `test-locker`, not the value. Local
reveal prints the synthetic value only when the PIN and confirmation pass.

- [ ] Vault item stored.
- [ ] `vault list` shows only the label.
- [ ] Local reveal worked.
- [ ] No vault value appeared in logs or chat replies.

### 3.4 Reminders

```bash
xcore reminders add "in 2 minutes" "Check the alpha test kettle"
xcore reminders list
```

Expected: the reminder is listed with a future time. Keep the gateway running
for about two minutes. The reminder fires once and the list shows it as done.

```bash
xcore reminders list
xcore reminders cancel <ID>
```

Expected: a pending test reminder can be cancelled. Use the ID from the list.

- [ ] Reminder created and listed.
- [ ] Reminder fired once while the gateway ran.
- [ ] Cancel worked.

### 3.5 Durable tasks and approval

```bash
xcore chat "calculate 6 * 7"
xcore tasks
```

Find the calculation task in the list and copy its ID. Then run:

```bash
xcore task <ID>
xcore tasks run
```

Expected: the calculation creates a task with status `done` and result `42`.
Running tasks again does not duplicate finished work.

Create a calendar task without a real calendar server:

```bash
xcore task add calendar "Alpha synthetic event" "tomorrow at 10:00"
xcore tasks
xcore task <ID>
```

Expected: the task is `waiting_approval`. It does not write anywhere before
approval.

```bash
xcore task <ID> cancel
xcore task <ID> resume
```

Expected: cancel works on the waiting task. Resume returns it to the queue. A
finished task refuses cancel.

- [ ] Chat task became durable and `done` with result `42`.
- [ ] Calendar task waited for approval.
- [ ] Cancel and resume worked.
- [ ] Finished task refused cancel.

### 3.6 Restart recovery

```bash
xcore stop
xcore restart
xcore status
xcore tasks
xcore task <ID>
xcore memory search dentist
```

Use the same calculation task ID from the task list in step 3.5. Expected: tasks
and memory survive the restart. The gateway returns to `ready`.

- [ ] Data survived a restart.
- [ ] Task list and memory search still show the saved records.

### 3.7 Offline behaviour

Disconnect Wi-Fi or unplug the network cable. Keep the gateway running and try:

```bash
xcore chat "calculate 12 * 12"
xcore memory search dentist
xcore reminders list
xcore tasks
```

Expected: local rules, memory, reminders and tasks still work with no network.
Cloud stays off. No command hangs or invents a cloud answer.

Restore the network connection when done.

- [ ] Local flow worked with the network disconnected.
- [ ] X did not claim a cloud answer while offline.

### 3.8 Safe local device dry run

```bash
xcore device dry-run volume 40%
xcore device dry-run brightness 50%
```

Expected: the output shows the action, risk and planned change. Nothing changes
on the laptop.

- [ ] Dry run showed risk and made no change.

---

## 4. Connect through the local HTTP API

Create a private alpha token. The output is written to a private file, not to
the shell history:

```bash
xcore token new --scope chat,status,memory:read,tasks > "$XCORE_HOME/alpha-token.json"
chmod 600 "$XCORE_HOME/alpha-token.json"
export JARVIS_TEST_TOKEN="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["token"])' "$XCORE_HOME/alpha-token.json")"
```

The gateway listens on `http://127.0.0.1:8765` by default. Use the port saved as
`JARVIS_PORT` in `$XCORE_HOME/env.sh` if port 8765 was busy.

```bash
curl -sS -H "Authorization: Bearer $JARVIS_TEST_TOKEN" http://127.0.0.1:8765/v1/status
curl -sS -X POST -H "Authorization: Bearer $JARVIS_TEST_TOKEN" -H 'Content-Type: application/json' \
  -d '{"text":"calculate 8 * 8"}' http://127.0.0.1:8765/v1/chat
curl -sS -H "Authorization: Bearer $JARVIS_TEST_TOKEN" http://127.0.0.1:8765/v1/tasks
curl -sS -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8765/v1/status
```

Expected: status returns JSON with `ready`. Chat returns a reply with `64` and
a task ID. Tasks returns a list. The request without a token returns `401`.

Test the provider-scoped context packet:

```bash
curl -sS -X POST -H "Authorization: Bearer $JARVIS_TEST_TOKEN" -H 'Content-Type: application/json' \
  -d '{"query":"dentist","provider":"local"}' http://127.0.0.1:8765/v1/context/packet
```

Expected: the packet contains confirmed facts separately from unconfirmed
records, with source and time. It does not contain any vault value.

- [ ] Token was stored in a private file.
- [ ] Status route worked with the token.
- [ ] Chat route returned a reply and task.
- [ ] Task list worked.
- [ ] No-token request returned `401`.
- [ ] Context packet contained no vault value.

---

## 5. Connect the dashboard (Vercel host, A10 API)

The dashboard should run on Vercel, not on the phone. Only the gateway API
comes from the A10, so the dashboard uses no phone RAM. Direct mode lets the
Vercel server routes call the gateway over an HTTPS tunnel. The gateway token
stays on the server and never goes to the browser. The dashboard also needs a
Supabase Auth session for the owner. The full guide is
[VERCEL_DASHBOARD.md](VERCEL_DASHBOARD.md). For this alpha test you can use a
local preview on the laptop.

Create a dashboard token with the scopes used by the direct views:

```bash
xcore token new --scope admin,tasks,status,chat,time,memory:read,memory:write,worker \
  > "$XCORE_HOME/dashboard-token.json"
chmod 600 "$XCORE_HOME/dashboard-token.json"
```

### 5.1 Automated browser check (no Supabase project needed)

This check starts a real temporary gateway, SQLite database and local
Supabase-compatible auth fixture. It signs in, chats, checks tasks, providers,
routing, embeddings, Google, backup, worker fencing and restart persistence.

```bash
cd dashboard
npm ci
npm run build
npx playwright install chromium
npx playwright test direct.spec.ts
cd ..
```

Expected: `1 passed`. The test cleans up its temporary directory. If Chromium
system libraries are missing on your Linux distribution, install them with your
package manager or run the manual dashboard below.

- [ ] Dashboard production build passed.
- [ ] Direct-mode browser test passed.

### 5.2 Dashboard with your Supabase owner account

Use a disposable Supabase project for alpha testing. Never use the service role
key in the dashboard.

1. In the Supabase SQL editor, run both migrations in order:
   `supabase/migrations/20261214000000_backup.sql` and
   `supabase/migrations/20261214010000_dashboard.sql`.
2. Create the owner Auth user. Disable new signups after provisioning.
3. Run `bash xcore.sh setup`. Give the Supabase project URL, the public anon
   key and the owner Auth UUID, plus the backup token, recovery passphrase and
   relay mail key when prompted. Setup checks the project, creates the
   dashboard gateway token, writes `dashboard/.env.local` with mode `600`,
   asks for the public HTTPS gateway URL for direct mode, and builds and starts
   the local preview at `http://127.0.0.1:3000` by default. Copy the printed
   variables into Vercel Project Settings → Environment Variables (see
   [VERCEL_DASHBOARD.md](VERCEL_DASHBOARD.md)).
4. Open your Vercel URL, or `http://127.0.0.1:3000` for the local preview, in
   a browser and sign in as the owner.

The manual path is the same: create `dashboard/.env.local` with `SUPABASE_URL`,
`SUPABASE_ANON_KEY`, `OWNER_ID`, `JARVIS_GATEWAY_URL` (the HTTPS tunnel URL,
for example `https://gateway.example.ts.net`, or `http://127.0.0.1:8766` from
`env.sh` for a local preview) and `JARVIS_GATEWAY_TOKEN` (from
`$XCORE_HOME/dashboard-token.json`), then run `npm ci && npm run build && npm
start -- -H 127.0.0.1 -p 3000` in `dashboard/`.

Check:

- Overview shows gateway status `ready` and direct mode is on.
- Chat `calculate 4 / 2` returns `2` and the task appears under Tasks.
- Tasks, Approvals, Progress, Memory, Decisions, Reminders, Providers, Routing,
  Models/Embeddings, Google, MCP, Telegram, Voice, Workers, Patches, Backup,
  Device, Privacy, Vault and Settings pages load. Each page shows real data or
  a clear empty/offline state.
- An action in Tasks changes the task in the gateway.
- No page, browser network call or dashboard response shows the gateway token
  or a vault value.
- Sign out clears the session. A second non-owner account is denied.

Stop the dashboard with `Ctrl+C`. Remove `dashboard/.env.local` after testing.
Never commit or deploy it.

- [ ] Owner sign-in worked (Vercel URL or local preview).
- [ ] Non-owner access was denied.
- [ ] Direct Chat and Tasks actions worked.
- [ ] All pages loaded with real or clear empty state.
- [ ] No token or vault value appeared in the browser.
- [ ] Sign out worked and `.env.local` was removed.

---

## 6. Connect a Linux coding worker (optional; can be set up later)

Heavy coding jobs run on a Linux laptop, not the phone. The owner approves the
job. The worker never pushes or deploys.

### 6.1 Prepare a disposable repository and token

```bash
testrepo=$(mktemp -d)
chmod 700 "$testrepo"
git -C "$testrepo" init -q
printf 'old\n' > "$testrepo/app.txt"
git -C "$testrepo" add app.txt
git -C "$testrepo" -c user.name=owner -c user.email=owner@example.com commit -qm init
printf 'export JARVIS_WORKER_REPOS=%q\n' "$testrepo" >> "$XCORE_HOME/env.sh"
chmod 600 "$XCORE_HOME/env.sh"
xcore restart
```

Create a private worker token file:

```bash
xcore token new --scope worker > "$XCORE_HOME/worker-token.json"
chmod 600 "$XCORE_HOME/worker-token.json"
python3 - "$XCORE_HOME/worker-token.json" "$XCORE_HOME/worker.token" <<'PY'
import json, os, sys
token = json.load(open(sys.argv[1]))["token"]
fd = os.open(sys.argv[2], os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
os.write(fd, (token + "\n").encode())
os.close(fd)
PY
rm -f "$XCORE_HOME/worker-token.json"
```

### 6.2 Queue and approve one synthetic job

Write `$XCORE_HOME/job.json` with the disposable repository path. Replace
`<TESTREPO>` with the printed value of `$testrepo`:

```json
{
  "repo": "<TESTREPO>",
  "base": "HEAD",
  "task": "Write hello into app.txt and keep the check green",
  "backend": ["python3", "-c", "from pathlib import Path; Path('app.txt').write_text('hello\\n')"],
  "tests": [["python3", "-c", "assert open('app.txt').read().strip() == 'hello'"]],
  "network": false
}
```

Queue the coding task. It starts in `waiting_approval`:

```bash
export DASH_TOKEN="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["token"])' "$XCORE_HOME/dashboard-token.json")"
curl -sS -X POST -H "Authorization: Bearer $DASH_TOKEN" -H 'Content-Type: application/json' \
  -d "{\"kind\":\"coding\",\"title\":\"Alpha worker job\",\"job\":$(cat "$XCORE_HOME/job.json")}" \
  http://127.0.0.1:8765/v1/tasks
xcore tasks
```

Copy the task ID, then approve it and run one worker pass:

```bash
xcore task <ID> approve
python3 tools/worker/daemon.py --gateway http://127.0.0.1:8765 --name alpha-laptop \
  --token-file "$XCORE_HOME/worker.token" --once
xcore task <ID>
```

Expected: approval moves the task to the queue. The daemon registers, leases
the job once, runs the backend and check in a disposable checkout, writes a
patch report and completes the task as `done`. Nothing is pushed. If the host
blocks Linux user namespaces, the worker refuses `"network": false`. For this
synthetic disposable job only, you may set `"network": true` and retry.

Review the patch in the dashboard (Workers/Patches) or with
`GET /v1/patches` using the dashboard token. Approve or reject it explicitly.

- [ ] Job waited for owner approval.
- [ ] Worker registered and completed one pass.
- [ ] Task status became `done` and patch was visible.
- [ ] Nothing was pushed or deployed.
- [ ] Test repository contained no remote or credentials.

Clean up:

```bash
rm -rf "$testrepo"
```

---

## 7. Connect Telegram (required)

Telegram is required in the full setup. For a pure offline alpha test, press
Enter at the Telegram prompt and skip this section for now. Add it later with
`xcore setup`.

1. In Telegram, create a bot with `@BotFather` and copy its token.
2. Add `JARVIS_BOT_TOKEN` to `$XCORE_HOME/env.sh` privately with your editor.
   Keep the file mode `600`, then run `xcore restart`.
3. Set a dedicated test PIN with protected input and start pairing:

   ```bash
   read -rs -p 'New PIN: ' PIN; echo
   printf '%s\n' "$PIN" | xcore pair
   unset PIN
   ```

4. In a private chat with the bot, send `/pair CODE` within five minutes.
5. Test `/status`, `/help`, `/tasks`, `/remind in 2 minutes Synthetic check`.
6. Test with a second Telegram account: it must be ignored.
7. If a worker task completed while paired, check that the owner receives one
   asynchronous result message.

Expected: only the paired owner gets replies. Vault requests never send the
value in Telegram. Deletion is best effort; prefer local reveal for sensitive
use. Revoke the test bot token when done.

- [ ] Bot paired to the owner only.
- [ ] Stranger messages were ignored.
- [ ] `/status`, `/tasks` and reminder worked.
- [ ] No secret appeared in a message.
- [ ] Worker result notification arrived once (if tested).

---

## 8. Alpha sign-off

| Area | Result | Evidence |
| --- | --- | --- |
| Automated checks and offline scenario test | | |
| Launcher start, stop and restart | | |
| Offline rules, memory, provenance and correction | | |
| Decisions | | |
| Vault with synthetic value | | |
| Reminders and offline behaviour | | |
| Durable tasks, approval, cancel and resume | | |
| Restart recovery | | |
| HTTP API and token checks | | |
| Dashboard direct mode (automated or manual) | | |
| Linux worker (optional) | | |
| Telegram (required) | | |
| No secret or vault value in outputs | | |

**Alpha pre-test passes when**

- Every required box above is ticked.
- Every failed item has the command, output and machine state recorded.
- No vault value or credential appears in output, logs, screenshots or commits.
- The result is recorded as host evidence only.

---

## 9. Clean-up

```bash
xcore stop
cd dashboard && rm -f .env.local && cd ..
```

- Remove `$XCORE_HOME` if you do not need the synthetic test data.
- Revoke test API tokens and any Telegram bot token you created.
- Delete disposable Supabase projects and test repositories.
- Delete `dashboard/.env.fixture` if you ran the fixture test.
- Do not commit `.env`, `.env.local`, tokens, keys or private output.

**Report template**

```text
Date:
Commit / build:
Linux distribution:
Test section:
Command or action:
Expected result:
Actual result:
Evidence file or screenshot:
Pass / Fail / Blocked:
Next action:
```
