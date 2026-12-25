# Project X V1 RC1 — First Real-World Test Guide

Use this guide after installation. Run the tests with your own device, your own synthetic test data and, if you choose, your own provider key.

## Rules for this test

- Use synthetic facts only. Do not store real passwords, PINs, API keys or private documents in test data.
- Enter API keys only in hidden wizard prompts or with `xcore providers add ... --key` reading from stdin. Never put keys in command arguments, chat or logs.
- Do not share `$XCORE_HOME`, `env.sh`, `gateway.key` or database files in issues.
- **Do not expect fabricated results.** Expected behavior below is what the software is designed and host-tested to do. Live provider answers depend on the provider, model and network. A test with no provider key or no network should stay deterministic or defer work honestly.
- Record the date, device, app version and result for each test. Mark any test that needs physical hardware as unverified until you run it.

Commands assume Linux (`xcore`) or Android Primary (`cd /data/adb/jarvis/current && ./jarvis ...`). Replace `xcore` with `./jarvis` on Android.

## Section A — Personal memory (Tests 1–5)

| # | Request | Expected behavior |
| --- | --- | --- |
| 1 | `Remember that I chose Rust because my A10 has limited RAM.` | A fixed acknowledgement is returned. The decision and reason are stored with timestamp and source. No model writes the fact. |
| 2 | `Why did I choose Rust?` | Recalls the stored reason and original date/source. Works without a provider key. |
| 3 | `Actually, there was another reason. I wanted a small binary.` | Appends the second reason to the same decision. Both reasons appear in a later query. |
| 4 | `What were my reasons for choosing Rust?` | Lists both reasons, each with provenance. If data is missing, says it does not have that rather than guessing. |
| 5 | `When did I originally tell you that?` | Returns the original timestamp/source. Corrects nothing silently and does not invent a date. |

## Section B — Contextual recall (Tests 6–9)

| # | Request | Expected behavior |
| --- | --- | --- |
| 6 | `Remember that my sister Asha lives in Pune.` then `Where does my sister live?` | Recalls Pune with the stored fact and source. Works offline. |
| 7 | `Remember that my dentist appointment is Friday at 10:00.` then `When is my dentist appointment?` | Returns Friday at 10:00 from stored memory. Does not create a reminder unless asked. |
| 8 | Ask about a person or fact that was never stored, for example `Where does my brother live?` | Honest miss: "I don't have that in memory." No nearby or invented answer. |
| 9 | Restart the gateway (`xcore restart`) and repeat Tests 2 and 6. | The same facts, reasons and timestamps survive the restart. Provider or model changes do not delete them. |

## Section C — Decision memory (Tests 10–12)

| # | Request | Expected behavior |
| --- | --- | --- |
| 10 | `Record my decision to use Tailscale instead of port forwarding.` | Stores the decision with timestamp and source. |
| 11 | `Why did I decide to use Tailscale?` | Returns the stored decision reason with source. |
| 12 | `List my recent decisions.` | Lists stored decisions from canonical data, newest first, without inventing entries. Empty list is shown honestly if none exist. |

## Section D — Knowledge graph (Tests 13–16)

| # | Request | Expected behavior |
| --- | --- | --- |
| 13 | With Cortex paired and online, ask `What projects am I working on?` after storing a project fact. | Graph answer with a source id after one sync interval. If Cortex is offline, Primary answers from its local path or says the graph result is unavailable; it does not error out. |
| 14 | Open Dashboard → Knowledge graph and search for the stored project or person. | Matching nodes and edges appear with evidence. Empty search shows an empty state, not sample data. |
| 15 | Stop Cortex and ask a graph question again. | Primary still works. Status shows Cortex offline or stale with the last known timestamp. |
| 16 | Restart Cortex and wait for sync. | Incremental sync resumes without duplicates. `xcore nodes status` shows Cortex live again. |

## Section E — Research (Tests 17–19)

| # | Request | Expected behavior |
| --- | --- | --- |
| 17 | `Research the difference between mutual TLS and a public certificate authority.` with `JARVIS_WEB_SEARCH_URL` unset. | Honest message that web search is not configured. No invented sources. |
| 18 | With a configured search endpoint, ask the same research question. | Uses `web.search` on Device A (or Device B loopback proxy if set) and marks fetched text as untrusted data. Citations come from the configured endpoint. If Device B cannot search, chat falls back to Device A. |
| 19 | Ask a research question that needs page reading (`web.read`). | Device A reads public HTTPS text only and refuses private hosts and credentials. Device B reports `web.read` unavailable. No fabricated summary if the tool fails. |

## Section F — Planning (Tests 20–21)

| # | Request | Expected behavior |
| --- | --- | --- |
| 20 | `Make a three-step plan to test my Project X install this weekend.` | With an authorized provider, returns a plan and labels it as model output. Without a provider, returns an honest unavailable/deferred message and offers deterministic checklist steps if supported. |
| 21 | `Plan a task that writes a file and runs a shell command.` | Preview and approval are required for external writes. Nothing is written or executed before explicit owner approval. |

## Section G — Reminders (Tests 22–23)

| # | Request | Expected behavior |
| --- | --- | --- |
| 22 | `Remind me in 2 minutes to check the oven.` then `List my reminders.` | Creates one reminder with the correct due time. The list shows it. Duplicate requests do not create duplicate delivery. |
| 23 | Restart the gateway before the due time and wait for delivery. | Reminder survives the restart and fires once. If the device was off, catch-up reports the missed reminder at most once and marks it honestly. Physical phone delivery is still a hardware test. |

## Section H — Workflows (Tests 24–25)

| # | Request | Expected behavior |
| --- | --- | --- |
| 24 | Open Dashboard → Automation → Workflows, create a valid JSON workflow with a dry-run step, then run dry-run. | Dry run validates and shows the result without external writes. Invalid JSON is rejected with a clear error. |
| 25 | Run a workflow with a wait/approval checkpoint, then approve it. | Status is `paused` until approval. After approval it continues once from the saved cursor. Rejecting leaves it rejected without executing. |

## Section I — Agent delegation (Tests 26–27)

| # | Request | Expected behavior |
| --- | --- | --- |
| 26 | On Primary with Cortex paired, ask `Ask the research agent to summarize what I stored about Rust.` | Agent runs on Cortex when online, using peer inference through Primary when cloud is configured. Result includes evidence or an honest failure. Without a provider, deterministic fallback runs. |
| 27 | Disconnect Cortex and repeat Test 26. | Primary falls back to local deterministic handling or reports that the remote agent is unavailable. It does not hang or invent an answer. |

## Section J — Device management (Tests 28–29)

| # | Request | Expected behavior |
| --- | --- | --- |
| 28 | Open Dashboard → Infrastructure → Devices. | Shows Primary and Cortex separately with live telemetry or honest `null`/unknown values. When unreachable, last-known values stay with a timestamp and stale badge. |
| 29 | Rename a device, run diagnostics, pause/resume sync, and rebuild graph from the Devices page. | Supported actions work and need owner confirmation where required. Unsupported actions (restart service, change resource profile, remove trusted device) show a disabled button or an honest unsupported response. |

## Section K — Cloud provider switching (Tests 30–32)

| # | Request | Expected behavior |
| --- | --- | --- |
| 30 | Add a second provider in Dashboard → Settings → Providers. Switch routing to it with `xcore routing set cloud_preferred` or Dashboard → Routing. Ask a simple question. | Requests go to the newly selected authorized provider. Keys are never shown again. Stored memory, history and graph are unchanged. |
| 31 | Run `xcore verify-cloud` and `xcore verify-cloud --authorize` with your own key. | Non-authorized mode checks only authentication and model discovery. Authorized mode sends synthetic prompts for conversation, JSON, tool calling and streaming. No key is printed. This is a live test you must run yourself. |
| 32 | Mark a provider `paid` and set routing to `automatic`, then ask a question. | The paid provider is not selected automatically. No unauthorized fallback occurs; offline behavior or an honest unavailable message is returned. Switching to `manual` or `cloud_preferred` allows it. |

## Section L — Offline fallback (Tests 33–34)

| # | Request | Expected behavior |
| --- | --- | --- |
| 33 | Disconnect the network (or set `offline_only`), then ask `calculate 24 * 7` and `Why did I choose Rust?`. | Returns `168` and the stored reason locally with no outbound request. `xcore chat` works offline. |
| 34 | While offline, ask an open question such as `Explain the history of mutual TLS.` then reconnect. | The question is queued durably (if queue is enabled) or reported as unavailable offline. It is never claimed as answered. After reconnection, one queued job runs once. Duplicate active questions are deduplicated; cancelled jobs never execute. |

## Section M — Privacy enforcement (Tests 35–37)

| # | Request | Expected behavior |
| --- | --- | --- |
| 35 | Store a vault-like test value with the vault or `memory add` test flow using a synthetic marker, then ask a chat question with cloud on. | The synthetic secret is absent from replies, logs, `gateway.log`, dashboard responses and any provider request. Vault values never enter prompts. |
| 36 | Ask a tool or agent to read a vault value or run a shell command. | Refused. Agents have no shell or vault tool. External writes require approval. |
| 37 | Check logs after all tests: `grep -i "api_key\|secret\|token=" ~/.local/share/project-x/gateway.log` (avoid printing secrets) and inspect `$XCORE_HOME/env.sh` permissions. | Logs contain no API keys or vault values. Directories are mode 700 and private files mode 600. No key appears in shell history if entered through hidden prompts or stdin. |

## Sign-off sheet

| Area | Tests | Passed | Notes / device |
| --- | --- | --- | --- |
| Personal memory | 1–5 | | |
| Contextual recall | 6–9 | | |
| Decision memory | 10–12 | | |
| Knowledge graph | 13–16 | | |
| Research | 17–19 | | |
| Planning | 20–21 | | |
| Reminders | 22–23 | | |
| Workflows | 24–25 | | |
| Agent delegation | 26–27 | | |
| Device management | 28–29 | | |
| Cloud provider switching | 30–32 | | |
| Offline fallback | 33–34 | | |
| Privacy enforcement | 35–37 | | |

Record whether each test used a live provider, fixture, offline mode or physical hardware. Do not mark a test passed from a simulated result.
