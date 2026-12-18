# Project-X owner test guide

Use this guide to test Project-X yourself, step by step. Each step has a command or action, the result to expect, and a box to tick.

For a single end-to-end Linux alpha pre-test (launch, connect, offline flow, dashboard and worker), start with [OWNER_PRETEST_LINUX.md](OWNER_PRETEST_LINUX.md).

**Rules for every test**

- Use **synthetic data only** until a step passes. Do not use real passwords, codes or private notes.
- Keep keys, tokens, PINs and recovery keys in a private file or password manager. Never paste them into chat, shell arguments, commits or logs.
- Record only what you saw on the machine or phone you used. A host or QEMU result is **not** an A10 result.
- Keep test files in a private directory with mode `700`.
- Use a fresh disposable account or project when a live service is involved.

**Test record**

| Field | Value |
| --- | --- |
| Date | |
| Tester | |
| Commit / build | |
| Linux version | |
| Phone ROM / ABI | |
| Result | Pass / Fail / Blocked |

Legend: `[ ]` not run, `[x]` passed, `[!]` failed or blocked. Write the evidence file or screenshot name next to a failed item.

---

## 0. Prepare the Linux machine

### 0.1 Install tools

```bash
bash scripts/setup-linux.sh
command -v cargo >/dev/null || . "$HOME/.cargo/env"
bash scripts/setup-ndk.sh
```

Open a new shell, or run the NDK export lines that `setup-ndk.sh` prints, so
`ANDROID_NDK_HOME` is set. Expected: `rustc --version`, `cargo --version`,
`cargo ndk --version` and `echo "$ANDROID_NDK_HOME"` print values. Install Node
22 or newer and `ffmpeg` with `libopus` for the dashboard and voice tests.

- [ ] Linux setup script finished.
- [ ] NDK setup finished and `ANDROID_NDK_HOME` is set.
- [ ] `node --version` shows 22 or newer.
- [ ] `ffmpeg -version` works.

### 0.2 Run the automated host checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo test --workspace --locked --offline
python3 -m unittest tools/worker/test_worker.py
```

Expected: every command exits with code 0. The workspace test output ends with `test result: ok` for each suite and no failures.

- [ ] Format check passed.
- [ ] Clippy passed with no warnings.
- [ ] Workspace tests passed, 0 failed.
- [ ] Worker unit tests passed, 3 tests.

### 0.3 Run the full check script (optional, slower)

```bash
bash scripts/check.sh
```

Expected: exit code 0. This runs format, lint, tests, dependency checks and the secret-canary check.

- [ ] `scripts/check.sh` passed.

### 0.4 Check the dashboard build

```bash
cd dashboard
npm ci
npm run build
cd ..
```

Expected: build succeeds and shows `/api/direct` and `/api/tasks` as dynamic routes.

- [ ] Dashboard production build passed.

---

## 1. First run with the one-command launcher

### 1.1 Start setup

From the repository root:

```bash
bash xcore.sh
```

When asked for a Groq API key:

- For an **offline test**, press Enter. Cloud is required in the full setup; add it later with `xcore setup`.
- For a **live cloud test**, paste a Groq key with hidden input. Do this only if you confirmed the key is free and has no paid overage.

Expected: the script builds the gateway, writes `~/.local/share/project-x/env.sh` with mode 600, starts the gateway and installs the `xcore` command.

```bash
ls -l ~/.local/share/project-x/env.sh
```

Expected: `-rw-------` and owner is you.

- [ ] `xcore.sh` completed without errors.
- [ ] `env.sh` has mode 600.
- [ ] The script printed the next steps.

### 1.2 Use the launcher

Open a new terminal:

```bash
xcore status
xcore chat "calculate 24 * 7"
xcore chat "hello"
```

Expected: `status` shows `ready`. The calculation reply is `168`. The greeting gets a short reply.

```bash
xcore stop
xcore status
xcore restart
xcore status
```

Expected: after `stop`, the gateway is not ready. After `restart`, it is ready again.

- [ ] `xcore status` shows `ready`.
- [ ] Offline calculation returned `168`.
- [ ] `xcore stop` stopped the gateway.
- [ ] `xcore restart` started it again.

### 1.3 Open the interactive chat

```bash
xcore
```

Type `hello` and a calculation. Type `/exit` to leave.

Expected: X replies in the terminal and exits when you type `/exit`.

- [ ] Interactive chat works and `/exit` closes it.

---

## 2. Manual Linux gateway test

Use this section when you want to see the local API and CLI directly.

### 2.1 Build and start a private gateway

Terminal 1, from the repository root:

```bash
command -v cargo >/dev/null || . "$HOME/.cargo/env"
cargo build --locked -p jarvis-gateway --bin jarvis
bin="$PWD/target/debug/jarvis"
work=$(mktemp -d)
chmod 700 "$work"
printf 'Working directory is %s\n' "$work"
(cd "$work" && "$bin" serve)
```

Copy the printed working directory. Leave this terminal running.

Terminal 2:

```bash
bin="/absolute/path/to/repo/target/debug/jarvis"
cd /path/printed/above
"$bin" status
"$bin" doctor
"$bin" selftest
```

Expected: `status` shows `ready` and `models` shows `offline`. `doctor` prints the probe report. `selftest` passes the database check.

- [ ] Gateway started in a private directory.
- [ ] `status` shows `ready`.
- [ ] `doctor` printed probes.
- [ ] `selftest` passed.

### 2.2 Test rules and chat

Run from the same private directory:

```bash
"$bin" chat "calculate 24 * 7"
"$bin" chat "what is my name?"
```

Expected: the first reply is `168`. The second reply does not invent a fact. It says it does not have that or asks for clarification.

- [ ] Calculation worked offline.
- [ ] Unknown fact did not produce an invented answer.

### 2.3 Test memory and provenance

```bash
"$bin" chat "remember that my dentist appointment is on Friday at 10:00"
"$bin" memory add "Library card is on the desk"
"$bin" memory search dentist
```

Expected: the dentist fact appears in search results with its source. The library fact is stored.

```bash
"$bin" chat "where did you learn my dentist appointment"
"$bin" chat "correct my dentist appointment to Monday at 11:00"
"$bin" memory search dentist
```

Expected: the provenance reply shows the original statement and time. The correction replaces the live value. The old value stays in history, not as the live fact.

- [ ] Fact saved with a source.
- [ ] Search finds the fact.
- [ ] Provenance answer cites the original statement.
- [ ] Correction replaces the live value.

### 2.4 Test contradictions and decisions

```bash
"$bin" chat "remember that my locker code is 1111"
"$bin" chat "remember that my locker code is 2222"
"$bin" chat "why did I decide to use Rust"
"$bin" chat "I decided to use Rust because it is memory safe"
"$bin" chat "why did I decide to use Rust"
```

Expected: the conflicting locker values are preserved and X asks for clarification instead of silently overwriting. The decision is not invented before you state it. After you state it, the "why" question returns the choice, reason and source.

- [ ] Conflict kept open and clarification requested.
- [ ] Missing decision was not invented.
- [ ] Stored decision is returned with reason.

### 2.5 Test the vault

Use synthetic values only. The value is read from stdin so it does not appear in the command line.

```bash
printf 'synthetic-lock-code\n' | "$bin" vault put test-locker
"$bin" vault list
printf 'synthetic-lock-code\n' | "$bin" vault get test-locker --confirm
```

Expected: `vault list` shows the label `test-locker`, not the value. `vault get` asks for the PIN or confirmation and prints the value locally. If no PIN is set, set one with `"$bin" pair` first, using protected stdin. Do not paste real secrets.

- [ ] Vault item stored.
- [ ] `vault list` shows only the label.
- [ ] Local reveal works after PIN or confirmation.

### 2.6 Test reminders

```bash
"$bin" reminders add "in 2 minutes" "Check the oven"
"$bin" reminders list
```

Expected: the reminder appears with a future time. Wait about two minutes with the gateway running. The reminder fires once in the running gateway. The CLI list shows it as done.

To cancel a test reminder:

```bash
"$bin" reminders list
"$bin" reminders cancel <ID>
```

Expected: the reminder is removed or marked cancelled.

- [ ] Reminder was created and listed.
- [ ] Reminder fired once while the gateway ran.
- [ ] Cancel works.

### 2.7 Test durable tasks, pause, cancel and resume

```bash
"$bin" chat "calculate 6 * 7"
"$bin" tasks
"$bin" task 1
"$bin" tasks run
```

Expected: the chat creates a task with status `done` and result `42`. The task detail shows the same record. Running tasks again does not duplicate finished work.

For a cancel test, create a calendar task, but do not configure a real calendar server. Use a synthetic test:

```bash
"$bin" task add calendar "Test event" "tomorrow at 10:00"
"$bin" tasks
"$bin" task <ID>
```

Expected: the calendar task is `waiting_approval`. It must not write anywhere until you approve it. Merge or approve only with a fake or disposable MCP server. To test cancel and resume:

```bash
"$bin" task <ID> cancel
"$bin" task <ID> resume
```

Expected: cancel succeeds for a waiting task. Resume returns the task to the queue. A finished task cannot be cancelled; the CLI returns a conflict error.

- [ ] Chat task became durable and `done`.
- [ ] Calendar task waits for approval.
- [ ] Cancel and resume work on a waiting task.
- [ ] Finished task refuses cancel.

### 2.8 Restart recovery

Stop Terminal 1 with `Ctrl+C`. Start the gateway again in the same private directory. Run:

```bash
"$bin" tasks
"$bin" task 1
"$bin" memory search dentist
```

Expected: the task, memory and database remain. A task that was running during shutdown becomes `unknown`, not lost. On restart, the recovery loop can run ready chat tasks.

- [ ] Data survived a restart.
- [ ] Interrupted task shows `unknown` or was recovered.

### 2.9 Test the morning brief (required in full setup; current code starts paused)

```bash
"$bin" brief
"$bin" brief resume
"$bin" brief run
"$bin" brief
"$bin" brief pause
```

Expected: the current code starts the brief paused. The morning brief is required in the full setup, so run `brief resume` during setup. After `resume`, `brief run` queues one brief. Without configured MCP read tools, it reports no lines or an empty result and does not fail with fake data. `brief pause` returns it to paused.

- [ ] Brief starts paused until resumed during the required setup.
- [ ] Resume, run and pause work.
- [ ] No secrets appear in brief output.

### 2.10 Test phone dry-run commands on Linux

These are safe simulations. Do not confirm a real device change on Linux unless you mean it.

```bash
"$bin" device dry-run volume 40%
"$bin" device dry-run brightness 50%
```

Expected: the output shows the action, risk and planned change. It changes nothing.

- [ ] Dry run shows risk and no side effect.

---

## 3. HTTP API test

In Terminal 1, keep the gateway running. In Terminal 2, from the private directory:

```bash
"$bin" token new --scope chat,status,memory:read,tasks
```

Copy the token into a private variable without putting it in shell history, or read it from protected storage. Then:

```bash
export JARVIS_TEST_TOKEN='<token>'
curl -sS -H "Authorization: Bearer $JARVIS_TEST_TOKEN" http://127.0.0.1:8765/v1/status
curl -sS -X POST -H "Authorization: Bearer $JARVIS_TEST_TOKEN" -H 'Content-Type: application/json' \
  -d '{"text":"calculate 8 * 8"}' http://127.0.0.1:8765/v1/chat
curl -sS -H "Authorization: Bearer $JARVIS_TEST_TOKEN" http://127.0.0.1:8765/v1/tasks
curl -sS -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8765/v1/status
```

Expected: status returns JSON. Chat returns a reply and a task ID. Tasks returns a list. The request with no token returns `401`.

Also test the provider-scoped context packet:

```bash
curl -sS -X POST -H "Authorization: Bearer $JARVIS_TEST_TOKEN" -H 'Content-Type: application/json' \
  -d '{"query":"dentist","provider":"local"}' http://127.0.0.1:8765/v1/context/packet
```

Expected: the packet contains confirmed facts and separate unconfirmed records with source and time. It does not contain a vault value.

- [ ] Status route works with a valid token.
- [ ] Chat route creates a task and reply.
- [ ] Task list route works.
- [ ] No-token request returns 401.
- [ ] Context packet has no vault value.

Useful routes: `GET /v1/status`, `POST /v1/chat`, `POST /v1/context/packet`, `GET/POST /v1/tasks`, `POST /v1/tasks/{id}/cancel|resume|approve`, `GET /v1/tasks/{id}/events`, `GET/POST /v1/decisions`, `GET /v1/conflicts`, `POST /v1/conflicts/resolve`, `GET /v1/integrations`, `GET /v1/status` provider health. See [openapi.json](openapi.json).

---

## 4. Live Groq cloud test (B1)

Do this only after you confirm that your Groq key has a free entitlement and no metered overage.

### 4.1 Set private cloud settings

Run `bash xcore.sh` again if you skipped the key, or edit `~/.local/share/project-x/env.sh` privately. Do not print the key. Use `chmod 600`. Example keys to set:

```text
JARVIS_CLOUD_PROFILE=groq
JARVIS_CLOUD_KEY=<your key>
JARVIS_CLOUD_MODEL=<a free Groq model name from your console>
JARVIS_CLOUD_POLICY=ask
JARVIS_CLOUD_TOKENS=<daily token limit>
JARVIS_CLOUD_MICROS=<daily cost limit>
JARVIS_CLOUD_CALL_MICROS=<per-call cost limit>
JARVIS_CLOUD_TIMEOUT_MS=<timeout in milliseconds>
JARVIS_CLOUD_PROBE_A=<HTTPS URL that returns 204>
JARVIS_CLOUD_PROBE_B=<second distinct HTTPS URL that returns 204>
```

Keep `JARVIS_CLOUD_POLICY=ask` for one approved job at a time. Use `always` only after you trust the limits. Restart with `xcore restart`.

- [ ] Key is stored only in the private env file.
- [ ] Free entitlement confirmed in the provider console.
- [ ] Limits and probes set.

### 4.2 Enable and send one test question

From the gateway's private directory (or through `xcore chat`):

```bash
"$bin" cloud status
"$bin" cloud on
"$bin" chat "What is the capital of France?"
"$bin" jobs
```

Expected: the gateway accepts the job according to the policy. With `ask`, the job waits until approval:

```bash
"$bin" cloud approve <JOB_ID>
```

Then read the result:

```bash
"$bin" cloud result <JOB_ID>
```

Check provider status:

```bash
curl -sS -H "Authorization: Bearer $JARVIS_TEST_TOKEN" http://127.0.0.1:8765/v1/status
```

Expected: the reply is correct. `provider_health` shows `ok` or a clear error/quota state. The dashboard or status must never show your key.

- [ ] Cloud turned on.
- [ ] Test question got an answer.
- [ ] Provider health is visible and honest.
- [ ] No key or vault value appears in output.

### 4.3 Test free-only and offline fallback

- Set `JARVIS_CLOUD_POLICY=never` or run `jarvis cloud off`.
- Ask a simple calculation and a factual question.
- Disconnect the network and repeat.

Expected: local rules still work offline. Cloud stays off when disabled. There is no automatic paid fallback.

- [ ] Local answers work with cloud off.
- [ ] Network loss does not break local memory or tasks.
- [ ] Provider failure shows a waiting or error state, not an invented answer.

Record the result in `docs/PROGRESS.md` and change B1 in `docs/MASTER_CHECKLIST.md` only after a real call passes.

---

## 5. MCP tools, GitHub and approval tests

### 5.1 Configure a read-only test server

Create a private `mcp.json` in the gateway working directory from the examples in [stage-09.md](stage-09.md). Every server is disabled until `"enabled": true`. Start with a local test server or a read-only GitHub entry. Keep tokens in named environment variables, not in the file.

```bash
"$bin" mcp list calendar
"$bin" mcp list github
"$bin" mcp call <server> <read-tool> '{}'
```

Expected: only enabled servers appear with their scopes. Read calls run. A disabled server is refused.

- [ ] Server list shows enabled/disabled state and tool counts.
- [ ] One read call works with disposable data.
- [ ] Disabled server refuses calls.

### 5.2 Test exact-argument approval on a write

Use the calendar or write workflow with a disposable account or a fake adapter:

```bash
"$bin" task add calendar "Synthetic dentist" "tomorrow at 10:00"
"$bin" tasks
"$bin" task <ID> approve
```

Expected: the task starts as `waiting_approval`. No write happens before approval. After approval, the runner writes once with its idempotency key and reads the event back. If you change the task payload before approval, the old approval must not run.

- [ ] Write waited for approval.
- [ ] Approved write ran once and read back.
- [ ] Changed arguments were refused.

### 5.3 Test lost response handling

For a calendar task, disable the network after the write request and before the reply:

- Check the task in `jarvis tasks`.
- Confirm it becomes `unknown` and is not retried automatically.
- Check the calendar manually before you resume it.

- [ ] Lost response became `unknown`.
- [ ] Automatic retry did not create a duplicate.

### 5.4 Test GitHub presets

With a read-only GitHub MCP configured, run the read presets from [workflows](stage-09.md) or the workflow API: repo info, issues, PR and CI status. Create an issue or PR only in a disposable test repository. A write preset must wait for owner approval.

- [ ] GitHub read results are real and current.
- [ ] GitHub write preset waits for approval.
- [ ] Approval is bound to exact arguments.

---

## 6. Telegram owner test

1. In Telegram, message `@BotFather`, send `/newbot`, and copy the token.
2. Put `JARVIS_BOT_TOKEN` in the private env file. Restart the gateway.
3. Start pairing on the local socket with `"$bin" pair`. Copy the pairing code. Choose a dedicated test PIN.
4. In a private chat with the bot, send `/pair CODE` within five minutes.
5. Test with a second Telegram account: it must be ignored.
6. Test `/status`, `/help`, `/tasks`, `/remind in 2 minutes Synthetic check`, `/vault test-locker PIN`.

Expected: only the paired owner gets replies. `/vault` returns no value, deletes the command and sends a temporary notice that is deleted after the configured window. A wrong PIN causes a lockout alert. Local redemption requires `jarvis vault get LABEL --confirm --grant`.

- [ ] Bot paired to owner only.
- [ ] Stranger messages are ignored.
- [ ] Status, tasks and reminder work.
- [ ] Vault command contains no value in reply.
- [ ] Command and notice deletion works as far as Telegram allows.
- [ ] Wrong PIN causes an alert and lockout.

Note: Telegram deletion is best effort. Prefer local reveal for sensitive use.

---

## 7. Dashboard owner test

### 7.1 Local build and sign-in

From `dashboard/`:

```bash
npm ci
npm run build
npm start
```

Set these privately in the server environment:

```text
SUPABASE_URL=<project URL>
SUPABASE_ANON_KEY=<public anon key>
OWNER_ID=<your Supabase Auth UUID>
JARVIS_GATEWAY_URL=<reachable gateway URL>
JARVIS_GATEWAY_TOKEN=<server-only gateway token>
```

Never use a service role key. Apply both SQL migrations from `supabase/` first. Open the local URL in a browser and sign in with the owner account.

Expected: the sign-in page loads over HTTPS in production, login succeeds for the owner, and another account is denied by RLS and the owner check.

- [ ] Sign-in works for the owner.
- [ ] A non-owner account sees no owner data.
- [ ] Sign out clears the session.

### 7.2 Walk each page

Open each page and check it shows real data or a clear empty/offline state:

- Home: gateway status, heartbeat, report counts, direct/relay note.
- Chat: direct gateway chat and shared task history, or relay fallback.
- Memory: search, provenance, correction and delete tools.
- Tasks: status, kind, channel, approval count, next action, result, Approve, Cancel, Resume.
- Approvals: tasks waiting for approval.
- Calendar: calendar-kind tasks.
- Workers: worker list and patches with Approve/Reject.
- Integrations: configured MCP servers, no tokens.
- Models: status and provider health.
- Device: nodes from `/v1/nodes`.
- Backups: snapshots and restore steps.
- Settings: gateway status and encrypted report groups.

Expected: no page shows a vault value or gateway token. In direct mode, an action from Tasks changes the task in the gateway. With direct mode off, the page says so.

- [ ] All pages load in a browser.
- [ ] Direct task action works.
- [ ] No secret or vault value is visible in the page or network calls.

### 7.3 Optional local Supabase fixture test

Follow [stage-13.md](stage-13.md) `Clean local verification` with Docker and Chromium. Delete `dashboard/.env.fixture` and `dashboard/.env.local` after the test.

- [ ] Playwright and Lighthouse checks passed.

---

## 8. Supabase backup, restore and phone-loss test (J11)

Use a dedicated disposable Supabase project.

### 8.1 Set up sync

```bash
"$bin" sync setup
```

Store the one-time recovery key offline. Type `SAVED` when asked. Set these privately in the launcher:

```text
SUPABASE_URL=https://<project>.supabase.co
SUPABASE_ANON_KEY=<public anon key>
SUPABASE_TOKEN=<short-lived user access token>
JARVIS_DEVICE=<fresh device UUID>
JARVIS_RECOVERY=<recovery key>
```

Do not use the service role key. Run on charger for full backup:

```bash
"$bin" snapshot jarvis.db
"$bin" sync jarvis.db
```

Expected: sync reports success and publishes a full manifest. Run sync again; an unchanged database produces no new work. Check the Supabase table counts and that stored objects are encrypted ciphertext.

- [ ] Sync setup completed.
- [ ] Recovery key stored offline.
- [ ] First snapshot and sync passed.
- [ ] Second sync was incremental.
- [ ] Server holds encrypted content only.

### 8.2 Restore into a fresh target

```bash
JARVIS_DB=fresh.db JARVIS_RECOVERY="$JARVIS_RECOVERY" \
SUPABASE_URL="$SUPABASE_URL" SUPABASE_ANON_KEY="$SUPABASE_ANON_KEY" \
SUPABASE_TOKEN="$SUPABASE_TOKEN" JARVIS_DEVICE="$JARVIS_DEVICE" \
"$bin" restore --from supabase
"$bin" selftest restore
```

Expected: restore creates the schema, applies the full manifest and changes, checks row counts and vault hashes, then commits. `selftest restore` uses a separate scratch device ID and does not touch the live lineage. Compare row counts, task list, reminders and a synthetic vault value against the source.

- [ ] Restore into `fresh.db` passed.
- [ ] Task, reminder, memory and synthetic vault checks match.
- [ ] `selftest restore` passed.

### 8.3 Phone-loss drill on the A10

Do this only on a disposable install or a clean spare phone. Never wipe the owner's real database.

1. On the A10, complete sections 9.1 and 9.2 for installation.
2. Create synthetic facts, reminders and a vault item.
3. Run `current/jarvis snapshot jarvis.db` and `current/jarvis sync jarvis.db` on charger.
4. On a clean/spare A10 or fresh install, set the same Supabase settings and a **fresh database path**.
5. Run `JARVIS_DB=fresh.db current/jarvis restore --from supabase`.
6. Run `current/jarvis selftest restore`, open the restored database, and check facts, tasks, reminders and vault hash.
7. Record the actual A10 result in `docs/device-checklist.md` and `docs/PROGRESS.md`. Do not use host output as the phone result.

- [ ] Backup ran on the real A10.
- [ ] Restore ran on a clean/spare A10.
- [ ] Restored data matched.
- [ ] Result recorded and J11 updated.

---

## 9. Real A10 device tests

This section covers the deferred phone checks. Use synthetic data. Follow [runbook-a10-jan9.md](runbook-a10-jan9.md) for full detail and [device-checklist.md](device-checklist.md) for every item.

### 9.1 Build and verify the package

```bash
bash scripts/setup-ndk.sh
./build-release.sh
sha256sum dist/jarvis-*.tar.zst
```

Expected: two archives, arm64 and armv7, plus checksums. Keep the printed SHA-256 and verify it before install.

```bash
adb shell getprop ro.product.cpu.abilist
adb shell getprop ro.build.version.sdk
adb shell getprop ro.lineage.version
adb shell getprop ro.build.version.selinux
adb shell getenforce
adb shell su -c id
```

Expected: record the ABI, API level, ROM, SELinux mode and root method. Pick the matching package. Update assumptions A1 to A14 in [assumptions.md](assumptions.md) with measured facts only.

- [ ] Both packages built and checksums match.
- [ ] ABI and ROM facts recorded.
- [ ] Matching package selected.

### 9.2 Install and first boot

Extract on the laptop, copy to a fresh private directory on the phone, and run:

```sh
sh install.sh
```

Reboot. From `/data/adb/jarvis` or fallback `/data/local/jarvis`:

```sh
./current/jarvis status
./current/jarvis selftest
./current/jarvis doctor
```

Expected: Magisk `service.d` starts the gateway after reboot. `status` shows ready or a clear degraded state. No startup loop.

- [ ] Install script completed.
- [ ] Gateway starts after reboot.
- [ ] `status`, `selftest` and `doctor` run.
- [ ] Fallback path works if used.
- [ ] Only one heavy process runs at a time.

### 9.3 Identity, memory and service checks

Record actual values and compare them with [assumptions.md](assumptions.md):

```sh
adb shell cat /proc/meminfo | head -5
adb shell cat /proc/swaps
adb shell df -h /data
```

- [ ] Available RAM after boot recorded.
- [ ] Swap and free space recorded.
- [ ] Idle drain over one hour recorded.
- [ ] Wake lock released after a command.

### 9.4 Reminders, wake and offline delivery (I9)

1. Save a fact with a source. Restart the gateway and recall it.
2. Set a reminder two minutes ahead and lock the screen.
3. Turn on airplane mode and unplug the phone.
4. Confirm that the reminder fires.

Record the notification you actually saw. A database row is not proof of delivery. Reboot and confirm the reminder row is pending or fired, without a duplicate delivery.

- [ ] Fact survives restart.
- [ ] Reminder fired with screen off, unplugged and offline.
- [ ] No duplicate delivery.
- [ ] Reboot preserves reminder state.

### 9.5 Voice and button checks (E4)

```sh
adb shell su -c 'getevent -t'
```

Record one button press: down, repeat, up. Verify the event node, key code, hold time, tap toggle, vibration and barge-in.

Test:

- Button-to-first-word latency, warm and cold.
- Microphone gain and 16 kHz mono format.
- Interrupting speech stops audio playback.
- Text fallback when the microphone is disabled.
- Heat and battery after ten voice turns.

- [ ] Button event recorded.
- [ ] Push-to-talk and tap toggle work.
- [ ] Interrupting speech stops playback.
- [ ] Text fallback works.
- [ ] Latency, heat and battery recorded.

### 9.6 App tools and MCP on the phone

- Connect the calendar MCP fixture. Call one read tool.
- Create a calendar task and confirm it is `waiting_approval`.
- Approve it and check the event read-back.
- Repeat with denied approval: no event.
- Drop the network after a write: task becomes `unknown`, no duplicate.
- Configure read-only GitHub MCP if approved, check `jarvis mcp list github` and `jarvis brief` (required; current code starts paused, so resume it during setup).
- Resume brief, run it, check deduplication, then pause.
- Request the context packet with a saved fact and confirm no vault value appears.

- [ ] Read MCP tool works on A10.
- [ ] Calendar task waits for approval and reads back.
- [ ] Denied approval creates nothing.
- [ ] Lost network gives `unknown` without duplicate.
- [ ] Brief resumed during setup and deduplicated.
- [ ] Context packet has no vault value.

### 9.7 Upgrade, rollback and uninstall

1. Keep the previous release directory.
2. Take a backup.
3. Install a newer archive from a fresh staging directory.
4. Confirm the new version starts and data is intact.
5. Roll back with the documented symlink swap. Never downgrade a live database; restore a compatible backup to a fresh path instead.
6. Test `sh uninstall.sh` without `--purge`: personal data stays. Use `--purge` only on a disposable install.

- [ ] Upgrade worked and data stayed.
- [ ] Rollback worked.
- [ ] Uninstall without purge kept data.
- [ ] Purge worked on a disposable install only.

### 9.8 24-hour soak

Start only after the earlier sections pass:

```sh
python3 ci/soak.py
```

Keep the phone on charger. Check RSS trend, bounded logs, durable jobs and one delivery per reminder. Record every number in [metrics.md](metrics.md).

- [ ] 24-hour soak completed.
- [ ] RSS stayed bounded.
- [ ] Logs stayed bounded.
- [ ] One delivery per reminder.
- [ ] Numbers recorded in `metrics.md`.

---

## 10. Linux coding worker test

Use a disposable copy of a small test repository on a Linux laptop or Oracle Free.

Create a private job file, for example `job.json`:

```json
{
  "repo": "/absolute/path/to/approved-repo",
  "base": "HEAD",
  "task": "Change the greeting in app.txt and keep the test green",
  "backend": ["opencode", "run", "{task}"],
  "tests": [["python3", "-c", "assert open('app.txt').read().strip() == 'hello'"]],
  "network": false
}
```

Run:

```bash
python3 tools/worker/worker.py --job job.json --out /private/out
ls -l /private/out
```

Expected: the worker validates the job, makes a disposable checkout, removes git remotes, clears credentials, runs the backend and listed tests, and writes `patch.diff` and `report.json`. It never pushes or deploys. With `network: false`, namespaces must be available; otherwise the worker refuses the job unless you set `network: true` for a trusted job.

- [ ] Worker ran on a disposable checkout.
- [ ] No remote or credential remained in the checkout.
- [ ] `patch.diff` and `report.json` were written.
- [ ] Nothing was pushed or deployed.
- [ ] Network isolation refused or blocked network when requested.

---

## 11. Final sign-off

Mark each remaining item from [MASTER_CHECKLIST.md](MASTER_CHECKLIST.md):

| Item | What to verify | Result | Evidence |
| --- | --- | --- | --- |
| B1 | Live Groq call with verified free entitlement | | |
| J11 | Restore after phone loss on A10 | | |
| I9 | Reminder wake while offline, unplugged, screen off | | |
| E4 | Interruptible speech on A10 | | |
| I8 | Battery/thermal scheduling on A10 | | |
| C1, C3-C6, C8, C12-C14 | Live Google/app MCP workflows and read-back | | |
| C2 | Live read-only GitHub MCP and write approval | | |
| G1-G13 | Dashboard browser walk and direct-mode actions | | |
| K6 | `xcore.sh` run by owner on Linux | | |
| K8, K11, K16 | Boot startup, upgrade, rollback, uninstall, soak on A10 | | |
| F1-F9 | Real worker run on Linux or Oracle Free | | |
| CI | Main branch checks green | | |

**You are done when**

- Every automated host check passes.
- Every row above has a result and an evidence file.
- No A10 box is ticked from host or QEMU output.
- No secret or real vault value appears in a commit, log, message or test file.

If a check fails, write the exact command, output and device state in `docs/PROGRESS.md`. Do not mark the checklist row done. Fix the cause, then rerun only that check.

---

## 12. Clean-up after testing

```bash
xcore stop
```

- Remove temporary test directories that hold synthetic data if you do not need them.
- Delete `dashboard/.env.fixture` and `dashboard/.env.local` if created by the local fixture test.
- Revoke any test API tokens and Telegram bot tokens you no longer need.
- Delete or retire disposable Supabase projects and test repositories.
- Keep the recovery key offline only if the backup is still needed.
- Do not commit keys, tokens, recovery keys, `.env` files or private probe output.

**Report a test result**

```text
Date:
Commit / build:
Machine / phone:
Test number and name:
Command or action:
Expected result:
Actual result:
Evidence file or screenshot:
Pass / Fail / Blocked:
Next action:
```
