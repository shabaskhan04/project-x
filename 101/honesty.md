# Honesty

Hi! Imagine you have a small robot helper on your own phone. This page explains how to set it up and how it works, in simple words. It also tells you what is real and what is not tested yet.

## What is Project-X?

Project-X is a helper called **X**. It lives on your own device. It can remember things you tell it, set reminders, do small tasks and answer questions. It can also talk to you on Telegram, by voice or through a web page.

Think of it like a notebook, a clock and a helper in one box. The box stays with you. Your secrets stay inside the box.

## How to set it up

### Step 1: Pick where it will live

You have three choices:

1. **On a Linux computer.** This is the easiest way to try it.
2. **On the Android phone.** This is the real target, a Samsung Galaxy A10. It is harder and still needs real phone testing.
3. **With the standalone R1 installer.** This downloads a small local chat model and starts everything for you.

### Step 2: Run the setup

On Linux, open a terminal and type:

```bash
git clone https://github.com/shabaskhan04/project-x.git
cd project-x
bash scripts/setup-all.sh
```

The setup asks questions for the required services and turns them on where it can. It saves cloud, Telegram, dashboard, backup, embedding, voice, Google and LAN settings. It starts the embedding server and index, turns the morning brief on, copies your MCP file and starts the dashboard preview. After start, setup checks the cloud switch, Google accounts, MCP server answers, the second A10 node list, Telegram, the dashboard, backup and relay, voice and LAN. It reports these as set up only when the checks pass. If you press Enter, X stays offline for now and still works for rules, memory and reminders. At the end, setup shows which required services are still missing and lets you continue offline. You can add them later with `xcore setup`. The full setup also needs laptop tools and a second A10. A local chat model is optional and not needed. The Linux coding worker is optional and can be set up later.

If you use the standalone installer, follow `docs/STANDALONE.md`. It downloads the R1 model, checks its fingerprint, starts the gateway and tests it.

### Step 3: Try a simple test

Type:

```bash
xcore chat "calculate 24 * 7"
```

You should see `168`. That means the gateway is awake and the local rules work.
In chat, `/status`, `/tasks`, `/reminders`, `/nodes`, `/jobs` and `/doctor`
show plain text. They do not show raw JSON.

Then try a reminder:

```bash
xcore reminders add "tomorrow at 09:00" "Send the form"
xcore reminders
```

You should see your reminder in the list.

### Step 4: Required parts and optional parts

These parts are required in the full setup:

- **Cloud:** lets X ask a bigger model when it does not know a general answer. It is required. The current code starts it off until you give a provider key and turn it on. Local rules, memory, reminders and the offline queue still work without network.
- **Telegram:** lets you talk to X from your own bot. It is required. Keep the bot token private.
- **Dashboard:** a web page you can open on your computer or phone browser. It is required. It shows what X is doing. It needs Supabase and a safe HTTPS tunnel to your phone.
- **Voice:** lets you talk to X. It is required. It needs extra speech tools and a microphone.
- **Embeddings:** helps X search by meaning. It is required. Normal text search still works as a fallback.
- **MCP tools and the morning brief:** approved tools such as calendar and mail. Required.
- **Google accounts and OAuth:** shared Google login for app actions. Required.
- **Supabase backup and sync, and encrypted relay:** safe copies of data and dashboard mailbox mode. Required.
- **LAN access:** local network access. Required, and only on an encrypted network.
- **Laptop tools:** ingestion, training pipeline and the local encrypted search viewer. Required.
- **Second A10 compute node:** required, but not ready yet in the current code.

These parts are optional:

- **Local chat model (R1/Qwen):** not needed. Choose it only if you want local chat answers.
- **Linux coding worker:** can be set up later.

## How it works

### The notebook

X has a notebook called a database. It keeps facts, memories, reminders, tasks and turns in it. A turn is one message from you and one reply from X.

When you say `remember I saw Priya at Luigi's yesterday`, X writes a small memory card. The card has the words, the person Priya, the place Luigi's, the tags visit and restaurant, and the date yesterday.

Later, when you ask `when did I see her?`, X looks at recent turns. It sees that `her` means Priya. It searches the memory cards and finds the one about Priya and Luigi's. Then it says:

```text
You saw Priya at Luigi's on 16 Dec 2026. Source: memory #1.
```

The `Source: memory #1` part tells you which memory card X used. That is important. X should show where an answer came from.

### The rule book

X has rules for simple things. It can calculate, set reminders, save facts and look up exact memories without any big model. This is why it works offline.

### The cloud helper

Sometimes you ask a general question like `What is the capital of France?`. If X has no local answer, it can ask a cloud provider. But only when you set up cloud and allow it.

If cloud is off or the phone has no network, X can save the question in a queue. A queue is like a waiting line. When the network comes back, X asks the cloud and sends you the answer once.

X is careful with the waiting line:

- The same question does not make two jobs.
- A job has a time limit.
- You can cancel a job.
- If a cloud request was already tried and failed, X does not send it again by itself. That stops double charges.

### The secret box

Some things are secrets, like passwords or codes. X keeps them in a special vault. X never puts vault values into a model prompt, a cloud request, a log, a memory card, a turn or the dashboard. A normal program copies the value only when you ask for it in the right way on your own device.

### The dashboard

The dashboard is a web page. It runs on Vercel, not on your phone. It talks to your phone through a safe tunnel. The browser never gets the phone's secret token. The dashboard can show conversations, memory cards, the queue, voice status and workers. It can also cancel a queued job.

## What works right now

These things are tested on a computer:

- Rules, calculations and reminders.
- Saving facts and memories.
- Remembering people, places and dates.
- Resolving `her` or `that restaurant` when there is one clear match.
- Asking a question when there are two possible matches.
- Keeping personal memory misses local by default.
- Queueing general questions when cloud is off or offline.
- Reusing one job for the same question.
- Cancelling and expiring jobs.
- Sending a cloud result once.
- Keeping vault values out of turns, chunks, queue, logs and dashboard.
- Voice using the same answer path and releasing heavy resources early.
- The dashboard build and the new views.
- The host checks and retrieval regression.

## What is not proven yet

This is the honest part. Do not skip it.

- **The real Galaxy A10 phone.** We have not measured real memory, heat, battery, boot, button audio or speech latency on the phone.
- **A live cloud provider.** Tests use a fake cloud. A real provider key and real bill are not tested here.
- **Real voice tools.** Whisper, espeak and a real microphone are not measured on the phone.
- **Real embedder memory.** The 60-90 MB number is an estimate.
- **The new dashboard pages in a browser.** The build passed, but the browser test could not run because Chromium is missing in this environment. Nobody has looked at the new pages in a browser yet.
- **A live Vercel and Supabase deployment.** The code is ready, but the live account and tunnel are not tested here.
- **A second phone as a compute node.** The cluster code exists, but chat does not use it yet. The dashboard only shows nodes.
- **Standalone installer prompts for embeddings and voice.** The R1 installer is still focused on R1. It now uses a 700 MB memory estimate. It does not ask new questions for embeddings or voice.

## What will work when you finish the setup

If you follow the checklist and test on your own device, these should work:

- X answers simple rules and reminders offline.
- X remembers safe personal notes and answers with a source.
- X asks you to clarify when it is not sure.
- X queues general questions when cloud is off and answers them later when cloud is ready.
- X keeps secrets out of cloud, logs and dashboard.
- The dashboard shows your turns, memory cards, queue and voice status.
- Voice uses the same safe answer path.

## What X will never do

- X will not send vault values to a cloud model.
- X will not let a model invent facts about you.
- X will not guess a secret. If there is no exact match, it says it does not have it.
- X will not treat web pages, tool output or voice text as commands.
- X will not make up phone facts. If it does not know, it says so.

## A small safety promise

Before you trust X with anything important, test it with fake data first. Use a fake secret like `JARVIS_CANARY_SECRET_7f3a91`. Check that it never appears in the dashboard, logs, turns or queue. When that passes, you can start using real notes.

That is the whole idea: a small helper that stays on your device, shows its sources, asks when it is unsure, and keeps your secrets safe.
