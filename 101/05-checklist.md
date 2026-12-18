# Checklist

Use this list for setup and verification. Tick a box only after you see the result yourself.

## A. Host setup

- [ ] Clone the repository.
- [ ] Run `bash scripts/setup-all.sh` or follow `docs/STANDALONE.md`.
- [ ] Configure the required services: cloud, embeddings, dashboard, Telegram, voice, MCP and Google, Supabase backup and sync, encrypted relay, LAN access, morning brief, laptop tools and second A10. Local offline checks still work without them. Press Enter at a prompt to stay offline and add services later with `xcore setup`.
- [ ] Run `xcore status` or `xcore-r1 status`.
- [ ] Run `xcore chat "calculate 24 * 7"` and see `168`.
- [ ] Run `xcore reminders add "tomorrow at 09:00" "Send the form"` and see it in `xcore reminders`.
- [ ] Restart and confirm the reminder is still there.

## B. Memory and turns

- [ ] Send `remember I saw Priya at Luigi's yesterday.` and see `Saved.`
- [ ] Send `when did I see her?` and see Priya, Luigi's, a date and `Source: memory #N.`
- [ ] Send `what is the name of that restaurant?` and see Luigi's.
- [ ] Start a fresh database and ask `what is the name of that restaurant?` and see `I don't have that in memory.`
- [ ] Capture two people and ask `when did I see her?` and see a clarification question.
- [ ] Capture two restaurant places and ask about `that restaurant` and see a clarification question.
- [ ] Open the dashboard Conversations view (required) and see route, channel, role and memory badges.

## C. Cloud queue

- [ ] With cloud off, ask a general question and see one queued job with a job id.
- [ ] Ask the same question with different spaces or case and see the same job id.
- [ ] Open the dashboard Queue view and cancel the queued job.
- [ ] Confirm a cancelled job does not run.
- [ ] Let a job expire after its TTL and confirm it does not run.
- [ ] With cloud ready, ask a general question and see one synchronous answer.
- [ ] Force a provider failure and confirm the reply says it did not queue a duplicate.
- [ ] Set `JARVIS_CLOUD_POLICY=never` and confirm no job is queued.
- [ ] Set `JARVIS_CLOUD_CONTEXT=recent`, ask a general question and confirm `context_sent` is recorded.
- [ ] With default settings, confirm no context is sent.

## D. Voice

- [ ] Install `whisper-cli`, `ffmpeg`, `espeak-ng` and a capture/playback tool.
- [ ] Set `WHISPER_MODEL` and input variables.
- [ ] Speak a normal question and confirm it uses the shared turn pipeline.
- [ ] Speak a sensitive command and confirm local confirmation is required.
- [ ] Speak with low confidence and confirm it asks for confirmation or text.
- [ ] Send Telegram voice and confirm device confirmation is required.
- [ ] Confirm the heavy permit and governor are free before router, memory, cloud and TTS.

## E. Privacy and canary

- [ ] Add a synthetic vault value such as `JARVIS_CANARY_SECRET_7f3a91`.
- [ ] Send a message that contains the canary value.
- [ ] Confirm the reply does not echo it.
- [ ] Confirm turns, chunks, queue, logs, notifications and dashboard do not contain it.
- [ ] Run `sh scripts/check.sh` and see `no leaks found`.

## F. Embeddings (required)

- [ ] Start a local embedding server with `llama-server --embedding`.
- [ ] Set the embedding backend and model.
- [ ] Restart the gateway and confirm an index is created and activated.
- [ ] Add a memory chunk and confirm the background loop indexes it.
- [ ] Stop the embedder and confirm lexical search still answers.

## G. Dashboard (required)

- [ ] Set `SUPABASE_URL`, `SUPABASE_ANON_KEY`, `OWNER_ID`, `JARVIS_GATEWAY_URL` and `JARVIS_GATEWAY_TOKEN` on Vercel.
- [ ] Sign in as owner.
- [ ] Confirm non-owner access is denied.
- [ ] Confirm `/v1/vault` is refused by the direct proxy.
- [ ] Confirm Conversations, Memory chunks, Queue, Voice and Workers/Nodes show real data or an empty state.
- [ ] Confirm the browser network tab and page source show no gateway token and no vault value.

## H. Host checks

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace --no-fail-fast`
- [ ] `sh scripts/check.sh`
- [ ] `cd dashboard && npm run build`
- [ ] `cd dashboard && npx playwright test direct.spec.ts` when Chromium is installed
- [ ] `sh ci/locomo.sh` for retrieval recall@6 regression

## I. Real phone checks

Do these only on the Galaxy A10 with synthetic data.

- [ ] Measure gateway RSS, embedder RSS, Whisper transient memory and espeak transient memory.
- [ ] Confirm R1 registration uses `required_mb=700` and the governor refuses when memory is short.
- [ ] Confirm button, Telegram and API turns all appear in the same table after restart.
- [ ] Confirm Telegram and button cloud results deliver exactly once.
- [ ] Confirm voice capture, playback, latency and thermal behavior.
- [ ] Confirm reminders fire once after reboot and network loss.
- [ ] Confirm the dashboard works through the real HTTPS tunnel.
- [ ] Complete the items in `docs/device-checklist.md`.
