# Troubleshooting

## A required service is not set up yet

Cloud, embeddings, the dashboard, Telegram, voice, MCP tools and the morning brief, Google accounts, Supabase backup and sync, encrypted relay, LAN access, laptop tools and the second A10 are required in the full setup. Pressing Enter at setup only defers a service. Add it later with `xcore setup`. Local rules, memory, reminders and the cloud queue still work offline while a service is missing. A local chat model is optional and not needed. The Linux coding worker is optional and can be set up later.

## Direct mode is off

The dashboard says direct mode is off.

Fix: set `JARVIS_GATEWAY_URL` and `JARVIS_GATEWAY_TOKEN` on the Vercel server, then redeploy. Do not put the token in the browser.

## Gateway unreachable

The dashboard cannot reach the phone.

Check:

1. The phone gateway is running: `xcore status` or `xcore-r1 status`.
2. The tunnel is running and its URL matches `JARVIS_GATEWAY_URL`.
3. The phone is awake and on the network.

## Access denied

The signed-in user is not `OWNER_ID`.

Fix: sign in with the owner account or correct `OWNER_ID` in Vercel.

## Chat says I don't have that in memory

This is normal for a personal recall miss. X does not ask cloud to invent a personal answer.

Check that the memory was saved with `remember ...` and that the question uses the same person or place. If two people or places match, answer the clarification question.

## A general question did not go to cloud

Check:

1. Cloud is configured with a provider key and model.
2. Cloud is turned on with `jarvis cloud on`.
3. `JARVIS_CLOUD_POLICY` is not `never`.
4. The phone has network access.
5. The daily token or cost limit is not reached.

If cloud is off or offline, X may queue the question instead. Check the dashboard Queue view.

## A queued job never runs

Check:

1. Cloud is configured and turned on.
2. The job is not cancelled or expired.
3. The queue is not full.
4. The worker can reach the provider.

## Duplicate question made one job

This is expected. X normalizes the question and reuses the queued or running job.

## A failed cloud request was not queued again

This is expected. X does not duplicate a paid request after an attempted provider failure. Ask again later if you want a new try.

## Voice does not work

Check:

1. `whisper-cli` is installed.
2. `ffmpeg` with `libopus` is installed.
3. `espeak-ng` is installed.
4. `WHISPER_MODEL` points to a real model file.
5. `JARVIS_INPUT`, `JARVIS_MIC`, `JARVIS_KEY` and `JARVIS_BUTTON` are set correctly.
6. The phone has enough free memory.

## Dashboard build fails

Run:

```bash
cd dashboard
npm ci
npm run build
```

If Playwright fails with a missing browser, install Chromium with `npx playwright install chromium` or skip the browser test and report it as not run.

## A secret appears somewhere

Stop. Do not share the value. Remove the test data. Use only a synthetic canary value to reproduce the bug. Run `sh scripts/check.sh` and check the canary grep result.

## Where to look next

- [docs/device-checklist.md](../docs/device-checklist.md)
- [docs/OPERATIONS.md](../docs/OPERATIONS.md)
- [docs/QUICK_START.md](../docs/QUICK_START.md)
- [docs/VERCEL_DASHBOARD.md](../docs/VERCEL_DASHBOARD.md)
