# Quick start: dashboard and daily use

The [standalone R1 installer](STANDALONE.md) still runs offline without external services. The full Project-X setup requires the dashboard and the other required services listed in [Required and optional setup](../README.md#required-and-optional-setup). The diagram below describes the hosted dashboard deployment. A standalone R1 device also runs its own model server.

This is the short path. For every option and check, see
[SETUP.md](../SETUP.md), [A10_DEPLOYMENT.md](A10_DEPLOYMENT.md) and
[VERCEL_DASHBOARD.md](VERCEL_DASHBOARD.md).

## What runs where

```text
Browser ──HTTPS──▶ Vercel dashboard (Next.js UI + API routes)
                        │
                        ├──HTTPS tunnel──▶ A10 gateway 127.0.0.1:8765
                        │                    └── SQLite, vault, tasks, memory
                        └──HTTPS──▶ Supabase Auth + encrypted relay mailbox
```

- The **A10** runs only the gateway. It owns your data.
- **Vercel** runs the dashboard. It uses no phone RAM.
- **Supabase** handles sign-in and the encrypted relay (required in the full setup).
- The gateway token stays on the Vercel server. It never goes to the browser.

The dashboard is required in the full setup. The other required services are listed in [Required and optional setup](../README.md#required-and-optional-setup).

## 1. Set up the dashboard (one time)

### Step 1: Supabase

1. Create a private Supabase project.
2. In the SQL editor, run both files in order:
   `supabase/migrations/20261214000000_backup.sql` and
   `supabase/migrations/20261214010000_dashboard.sql`.
3. In Authentication → Users, create your owner user with email and password.
   Copy the User UID. Turn off new signups.
4. Copy the project URL and the public anon key. Never use the service role key
   in the dashboard.

### Step 2: Gateway token on the A10

On the A10, in `/data/adb/jarvis` (or `/data/local/jarvis`):

```bash
./current/jarvis token new \
  --scope admin,tasks,status,chat,time,memory:read,memory:write,worker \
  > dashboard-token.json
chmod 600 dashboard-token.json
```

Keep this file private. Do not paste the token into chat, a commit or a browser
variable.

### Step 3: HTTPS tunnel to the phone

Keep `JARVIS_LAN` unset. The gateway stays on `127.0.0.1:8765`. Start one
outbound tunnel on the A10:

- Cloudflare Tunnel: `cloudflared tunnel --url http://127.0.0.1:8765`
- or Tailscale Funnel: `tailscale funnel --bg 8765`

Copy the printed `https://…` URL. A named Cloudflare tunnel or Tailscale Funnel
keeps the same URL after a reboot. A quick Cloudflare tunnel gets a new URL on
each restart.

### Step 4: Vercel

1. Import the repository at vercel.com.
2. Set **Root Directory** to `dashboard`. Framework: Next.js. Node.js: 22 or
   newer.
3. Add these variables in Project Settings → Environment Variables:
   - `SUPABASE_URL` — `https://<project>.supabase.co`
   - `SUPABASE_ANON_KEY` — the public anon key
   - `OWNER_ID` — your Supabase Auth User UID
   - `JARVIS_GATEWAY_URL` — the HTTPS tunnel URL from Step 3
   - `JARVIS_GATEWAY_TOKEN` — the token from `dashboard-token.json`
4. Deploy.

### Step 5: First sign-in

Open the Vercel URL. Sign in with the owner email and password. The Overview
page should show `Ready`. Open **Telemetry** to see battery, temperature, CPU,
memory, storage and API use from the phone.

If you prefer a local preview first, run `bash xcore.sh setup` on the laptop.
It writes `dashboard/.env.local` and builds and starts the local preview at
`http://127.0.0.1:3000` by default.

## 2. Daily flow

1. Open the Vercel URL and sign in.
2. **Overview** shows gateway status, task counts, recent work and the last
   heartbeat.
3. **Chat** sends a question through the shared turn pipeline. **Conversations**
   shows durable turns from every channel with route, memory source and job
   badges. The default phone path has no local chat model: general questions
   need cloud when it is configured; personal recall misses stay local.
4. **Tasks** and **Approvals** show durable work. Approve, cancel or resume
   tasks here.
5. **Memory** shows facts, captured memory chunks and embedding status.
   **Queue** shows offline cloud questions and lets you cancel a queued job.
   **Voice** shows speech capability status. **Workers** shows worker leases
   and cluster nodes; the cluster is not wired into chat offload yet.
6. **Telemetry** shows all gateway endpoints, phone report groups, heartbeats,
   snapshots, recent requests, and device data: battery, temperature, CPU,
   memory, storage and API usage.
7. **Vault** opens a private file on the device. Values hide after 15 seconds.
   Vault values never go to the cloud or the dashboard server.
8. Sign out when you finish.

### Cloud context and queue defaults

- Cloud context is off by default. `JARVIS_CLOUD_CONTEXT=recent` sends at most
  the last three safe user turns for a general question and records
  `context_sent` on the turn. Commands, blocked requests and memory captures
  are never sent as context.
- Offline cloud questions queue only when cloud is configured, policy is not
  `never`, and `JARVIS_CLOUD_QUEUE` is not `0`. Duplicate normalized questions
  share one queued/running job. A failed provider attempt is not queued again.
- `JARVIS_CLOUD_PERSONAL=queue` is an explicit opt-in for personal recall
  misses; the default keeps them local.
- `JARVIS_CLOUD_QUEUE_TTL` defaults to 7 days and `JARVIS_CLOUD_QUEUE_MAX`
  defaults to 100 jobs.

If the phone is offline, the dashboard shows the last data and a warning. It
does not invent values.

## 3. Two A10s: primary and computing node

**Required in the full setup. Status: not ready as a one-click computing node.**

What exists today:

- The primary A10 runs the gateway, SQLite, vault, reminders and tasks.
- `jarvisd cluster` has a manual pairing protocol: generate node keys, exchange
  `pending.der`, share a one-time `jarvis-pair.code`, start
  `jarvisd cluster extension <B_IP>:9843` on the second A10, then run
  `jarvisd cluster pair <B_IP>:9843` on the primary. This is host-tested only.
- The Linux coding worker (`tools/worker/daemon.py`) runs on a Linux laptop or
  Oracle Free instance. It needs Python 3 and does not run on the A10.

What is missing for a real second-A10 compute node:

- The gateway chat path does not call the cluster yet. `jarvisd cluster` is a
  separate process and is not wired into `jarvis serve`.
- The Android package has no boot service for cluster extension mode.
- Cluster inference needs `services.toml`, local model files and a benchmark on
  both phones. Those checks have not run on a real A10.

So for now: use one A10 as the primary computer. Keep the second A10 as a spare
or test device. Do not depend on it for compute. The detailed protocol and
limits are in [stage-11.md](stage-11.md).

## 4. Common problems

- **`Direct mode is off`**: `JARVIS_GATEWAY_URL` or `JARVIS_GATEWAY_TOKEN` is
  missing in Vercel. Add both and redeploy.
- **`Gateway unreachable`**: the tunnel is down, the URL changed, or the phone
  gateway stopped. Check `http://127.0.0.1:8765/v1/status` on the phone.
- **`Access denied`**: the signed-in user is not `OWNER_ID`.
- **Telemetry shows `unavailable`**: the phone gateway is older than the
  dashboard. Update the gateway so it has `/v1/telemetry`.
- **Chat times out**: check that the phone is awake and the tunnel is up.
