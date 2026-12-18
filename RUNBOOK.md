# RUNBOOK: build Jarvis-Core with a laptop + ChatGPT Plus (Codex) + Kaggle

Follow top to bottom. Each block says what to type and what you should see. If a command differs on your system, check its `--help`; tools change.

---
## 0. What you need
- A laptop with 16 GB RAM (8 GB works but is slow) and 60 GB free disk. Linux, or Windows with WSL2 (Ubuntu), or macOS (adapt the apt lines to brew).
- ChatGPT Plus (Codex is included; usage is limited and shared with ChatGPT chat, so avoid long chats while building).
- Free accounts: GitHub, Kaggle (verify your phone number so GPUs unlock), Supabase, Vercel.
- A Telegram account (for the bot).

## 1. One-time laptop setup
Windows only: open PowerShell as admin, run `wsl --install -d Ubuntu`, reboot, then work inside the Ubuntu terminal for everything below.

```bash
unzip jarvis-build-kit.zip -d jarvis-core && cd jarvis-core
bash scripts/setup-linux.sh        # Debian/Ubuntu/WSL2. On Omarchy/Arch use: bash scripts/setup-arch.sh
                                   # (installs system packages, Rust, Android targets, cargo tools)
bash scripts/setup-ndk.sh          # downloads the Android NDK and saves its exports in ~/.bashrc
source ~/.bashrc
rustc --version && cargo ndk --version && echo $ANDROID_NDK_HOME
```
Install Node 20+ if the script told you to (https://nodejs.org). Docker is needed from Stage 2 onward.

## 2. Install the Codex CLI and sign in
Follow OpenAI's current Codex CLI install page, then:
```bash
codex --version
codex            # first run: choose "Sign in with ChatGPT" and use your Plus account
```
Inside Codex, `/status` shows your usage. Close it with Ctrl+C.

## 3. Create the git repo
```bash
bash scripts/bootstrap-repo.sh     # git init + first commit (+ optional private GitHub repo)
```

## 4. The session loop (repeat per stage; this is the whole method)
```bash
bash scripts/start-stage.sh 0      # makes branch stage-00, saves + prints the prompt, launches Codex
```
1. Let the agent produce its short plan. Read it. If it looks wrong, say so before it codes.
2. When it says it is done, in another terminal run:
   ```bash
   bash scripts/check.sh
   git diff --stat
   ```
3. Skim the diff and `docs/PROGRESS.md`. Ask the agent to fix anything odd. If checks fail, paste the output into `prompts/03-fix-failing-checks.md` and give it to the agent.
4. Run a review pass in a fresh session: give it `prompts/02-review-my-stage.md` (replace `{N}`).
5. When satisfied:
   ```bash
   bash scripts/finish-stage.sh 0     # re-runs checks, asks you to confirm, tags, merges into main
   ```
If you hit a usage limit mid-stage: wait for the reset (or buy credits), then start a fresh session with `prompts/05-resume-after-limit.md`. `docs/PROGRESS.md` is the memory between sessions, so make sure it is up to date.

## 5. Recommended order (maps to spec Section 16)
| Order | Stage | Milestone | Notes |
|---|---|---|---|
| 1 | 0 Foundation, probe, cross-compile, harness | M1 | Longest setup; do not rush. Ask it to measure RSS on the laptop. |
| 2 | 1 Storage | M1 | Run the review prompt twice; this protects your data. |
| 3 | 2 Retrieval | M1 | Needle test must be 100% before moving on. |
| 4 | 3 Time, reminders | M1 | |
| 5 | 5 Brain with mocked model (do 4 later) | M1 | Needs the golden conversations. |
| 6 | 4 Service manager | M2 | Now plug in real llama.cpp on the laptop. |
| 7 | 6 Gateway (API, CLI, Telegram) | M2 | Needs your bot token (section 7 below). |
| 8 | 14 Training | M2 | Start once the router/reader formats are frozen (section 8 below). |
| 9 | 7 Voice, 8 Cloud, 10 Android actions | M3 | |
| 10 | 9 MCP, 11 Cluster, 12 Sync, 13 Dashboard | M4 | Needs Supabase/Vercel (section 9). |
| 11 | 15 Ingestion, 16 Packaging | M5 | |
Then run `prompts/04-security-audit.md` once per milestone.

## 6. Running real models on the laptop (from Stage 4)
Ask the agent (inside the Stage 4 session) to write `scripts/fetch-models.sh` that downloads, with SHA-256 verification: Qwen2.5-0.5B-Instruct Q4_K_M GGUF, bge-small-en-v1.5 GGUF, whisper tiny.en. Models are never committed (see `.gitignore`).

## 7. Telegram bot token (required in the full setup)
Telegram is required in the full setup. Press Enter at the setup prompt to stay offline and add it later with `xcore setup`.
1. In Telegram, message **@BotFather**, send `/newbot`, follow the prompts, copy the token.
2. Put it in `secrets.toml` (gitignored), never in the repo or a chat: `telegram_token = "123456:ABC..."`.
3. In the running app you pair by sending `/pair CODE` to the bot once.

## 8. Training on Kaggle (Stage 14)
1. kaggle.com → Settings → verify phone → Create New Token (downloads `kaggle.json`). Then:
   ```bash
   pip install kaggle && mkdir -p ~/.kaggle && mv ~/Downloads/kaggle.json ~/.kaggle/ && chmod 600 ~/.kaggle/kaggle.json
   kaggle --version
   ```
2. Start Stage 14 with `prompts/06-training-stage-14-helper.md` appended to the start prompt. It generates `training/` and `docs/training-runbook.md`.
3. Upload the dataset it produces (`kaggle datasets create -p training/data_out`), open the notebook on Kaggle, set Accelerator = GPU, Internet = On only if it must download a base model, and "Save & Run All".
4. Quota is shown on your Kaggle Settings page (about 30 GPU-hours/week at the time of writing); a session ends after about 12 hours and only `/kaggle/working` is kept in the saved version. The notebook must checkpoint often.
5. Download the adapter outputs, run the eval script locally, and only then copy adapters into `models/<name>/<version>/`.

## 9. Supabase and Vercel (Stages 12 and 13)
The dashboard, Supabase backup and sync, and encrypted relay are required in the full setup. Cloud, embeddings, voice, MCP tools and the morning brief, Google accounts, LAN access, laptop tools and the second A10 are also required. A local chat model is optional and not needed; the Linux coding worker is optional and can be set up later.
```bash
npx supabase init && npx supabase start      # local Supabase in Docker for tests (needs Docker)
npx supabase login && npx supabase link --project-ref <your-ref> && npx supabase db push   # cloud project
npm i -g vercel && cd dashboard && vercel     # deploy the dashboard (root directory: dashboard)
```
Put `SUPABASE_URL`, `SUPABASE_ANON_KEY`, `OWNER_ID`, `JARVIS_GATEWAY_URL` (HTTPS tunnel to the phone gateway) and `JARVIS_GATEWAY_TOKEN` in Vercel's environment settings. See [docs/VERCEL_DASHBOARD.md](docs/VERCEL_DASHBOARD.md). The phone only ever gets a user token, never the service-role key.
When Stage 12 asks for the sync passphrase, store it in a password manager AND print/save the recovery key it shows once. Without them the encrypted backup cannot be read.

## 10. Packaging for the phone (Stage 16)
```bash
./build-release.sh                 # produces dist/jarvis-<version>-aarch64.tar.zst and -armv7.tar.zst
```
Do not install anything yet unless you have the phone ready. When you do:
1. Enable USB debugging, connect, `adb push` the probe: `adb push tools/probe.sh /data/local/tmp/ && adb shell su -c "sh /data/local/tmp/probe.sh" > probe.json`.
2. Send `probe.json` to your assistant (or paste into a new Codex session) using `prompts/07-device-results-for-claude.md` as the template; pick the ABI the probe reports.
3. Install the matching archive with its `install.sh`, run `jarvis doctor`, then work through spec Section 20 and fill `docs/metrics.md`.

## 11. Rules of thumb
- One stage per session; commit after every green step.
- Never paste secrets into chats or prompts. Use `secrets.toml`.
- If an agent claims a phone result, ask where the measurement is. Phone results come only from Section 20.
- If the agent's plan or code surprises you, stop it and ask why before continuing.
- Back up the repo remote and your Supabase recovery key.
