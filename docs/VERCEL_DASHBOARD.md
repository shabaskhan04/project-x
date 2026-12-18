# Vercel dashboard with the A10 gateway API

The dashboard runs on **Vercel**. The phone (Samsung Galaxy A10) runs only the
gateway and its SQLite data. It does not run Node.js or the Next.js server, so
the dashboard does not use phone RAM.

```text
Browser ──HTTPS──▶ Vercel dashboard (Next.js + Supabase Auth)
   │                     │
   │                     ├──HTTPS tunnel (direct mode)──▶ A10 gateway 127.0.0.1:8765
   │                     │                                  │
   └──HTTPS──▶ Supabase Auth + encrypted relay mailbox ◀────┘
```

The dashboard is required in the full setup. Encrypted relay mode is also required. Direct mode is the default when a tunnel URL is set.

## Total flow for one person

1. Create a Supabase project. Run both SQL migrations. Create the owner user.
2. On the A10, create a dashboard gateway token and keep it private.
3. Start a Cloudflare Tunnel or Tailscale Funnel to `http://127.0.0.1:8765`.
4. Import the repository on Vercel with Root Directory `dashboard`. Add the five
   environment variables in section 4. Deploy.
5. Open the Vercel URL. Sign in as the owner.
6. Use **Overview** for status and recent work, **Chat** to ask X,
   **Conversations** for durable turns with route/source/job badges, **Tasks**
   and **Approvals** to manage work, **Memory** for facts, memory chunks and
   embedding status, **Queue** to inspect or cancel offline cloud questions,
   **Voice** for speech capability status, **Workers** for leases and cluster
   nodes, **Telemetry** for device and API data, and **Vault** for local
   reveal.
7. The phone stays on the gateway only. Vercel runs the UI and API routes.

Short version with commands: [QUICK_START.md](QUICK_START.md).

Two modes work from the same deployment:

- **Direct mode:** the Vercel server routes `/api/direct` and `/api/tasks` call
  the A10 gateway through a public HTTPS tunnel. The gateway token stays in
  Vercel server environment variables and never reaches the browser.
- **Relay mode:** if no tunnel URL is set, the dashboard uses the encrypted
  Supabase mailbox. The phone polls it; no inbound phone port is needed.

## 1. Supabase project

1. Create a private Supabase project for the dashboard. Never put the service
   role key in the dashboard or in Vercel.
2. In the Supabase SQL editor, run both migrations in order:
   `supabase/migrations/20261214000000_backup.sql` and
   `supabase/migrations/20261214010000_dashboard.sql`.
3. In **Authentication → Users**, create the owner user with your email and a
   password. Copy its **User UID**. Turn off new signups after that.
4. Copy the project URL and the public **anon key** from **Project Settings →
   API**.

## 2. Gateway token for the dashboard

Create a private token on the A10 (or with `xcore` on the laptop) with the
scopes used by the direct views. Keep the output in a file with mode 600. Never
paste it into chat, a commit or a browser variable.

On the A10:

```bash
cd /data/adb/jarvis
./current/jarvis token new --scope admin,tasks,status,chat,time,memory:read,memory:write,worker \
  > dashboard-token.json
chmod 600 dashboard-token.json
```

With `xcore`:

```bash
xcore token new --scope admin,tasks,status,chat,time,memory:read,memory:write,worker \
  > "$XCORE_HOME/dashboard-token.json"
chmod 600 "$XCORE_HOME/dashboard-token.json"
```

## 3. Expose the A10 gateway over HTTPS (direct mode)

Keep `JARVIS_LAN` unset. The gateway stays on loopback `127.0.0.1:8765`. An
outbound tunnel from the phone to a public HTTPS URL forwards to loopback. The
tunnel terminates TLS; do not open the cleartext LAN listener to the internet.

Use one of these free options on the A10 (both publish ARM builds):

- **Cloudflare Tunnel.** Run `cloudflared tunnel --url http://127.0.0.1:8765`
  and copy the printed `https://…` URL. A quick tunnel gets a new URL on each
  restart. For a stable URL, create a named tunnel in the Cloudflare dashboard
  and route it to `http://127.0.0.1:8765`.
- **Tailscale Funnel.** Install Tailscale on the phone, then run
  `tailscale funnel --bg 8765` and copy the HTTPS URL it prints.

The tunnel URL is a public door to the gateway. Only a request with the bearer
token is accepted, and the dashboard proxy sends only allowlisted routes. The
read allowlist includes `/v1/turns`, `/v1/memory/chunks`, `/v1/queue`,
`/v1/voice/status` and `/v1/nodes`; queue cancel is allowed only for
`/v1/queue/<id>/cancel`. The direct proxy never returns the gateway token to
the browser. If the token leaks, create a new token and replace
`JARVIS_GATEWAY_TOKEN` in Vercel. Vault routes are not in the dashboard
allowlist.

## 4. Deploy the dashboard on Vercel

1. Import the repository at vercel.com. Set **Root Directory** to `dashboard`,
   framework to Next.js, and Node.js to 22 or newer. The build command is
   `npm run build`; install uses the committed `package-lock.json`.
2. Add these variables in **Project Settings → Environment Variables** for
   Production (and Preview if you need previews):
   - `SUPABASE_URL` — project origin, for example `https://<project>.supabase.co`
   - `SUPABASE_ANON_KEY` — the public anon key
   - `OWNER_ID` — the owner Auth user UUID
   - `JARVIS_GATEWAY_URL` — the public HTTPS tunnel URL to the A10 gateway, for
     example `https://gateway.example.ts.net`
   - `JARVIS_GATEWAY_TOKEN` — the token from `dashboard-token.json`

   Do not add `NEXT_PUBLIC_` to `JARVIS_GATEWAY_TOKEN`. Do not set the Supabase
   service role key.
3. Deploy. With the CLI:

   ```bash
   npm i -g vercel
   cd dashboard
   vercel
   vercel env add SUPABASE_URL production
   vercel env add SUPABASE_ANON_KEY production
   vercel env add OWNER_ID production
   vercel env add JARVIS_GATEWAY_URL production
   vercel env add JARVIS_GATEWAY_TOKEN production
   vercel --prod
   ```

   Paste each value at the hidden prompt. Do not put secrets in shell history.
4. Open the Vercel URL in a browser and sign in as the owner.

`/api/direct` and `/api/tasks` run on the Node.js runtime with
`maxDuration = 30` seconds. The proxy waits up to 25 seconds for the phone
gateway so a cloud reply that goes Vercel → tunnel → phone → provider can
finish.

## 5. Check the deployment

- Sign in as the owner. A second account shows `Access denied`.
- Overview shows gateway status `Ready` and direct mode is on. The task chart
  and completion gauge show real gateway counts, or a clear empty state.
- Telemetry shows **Device telemetry**: battery percent and temperature, CPU
  temperature and usage, memory, storage, uptime, API tokens and cost used
  today, provider health, and the raw `/v1/telemetry` JSON.
- Chat `calculate 4 / 2` returns `2`. The task appears under Tasks.
- Approvals, Progress, Memory, Decisions, Reminders, Providers, Routing, Local
  models, Embeddings, Google, MCP, Telegram, Voice, Workers, Patches, Telemetry,
  Backup, Device, Privacy and Vault pages load with real data or a clear empty
  state. Telemetry shows every read-only gateway endpoint, every phone report
  group, heartbeats, snapshots and recent relay requests.
- An action in Tasks changes the task on the gateway.
- The browser network tab and page source show no gateway token and no vault
  value.
- Sign out returns to the login screen.

## Device telemetry

`GET /v1/telemetry` on the gateway returns:

- `device.battery`: percent, status, charging flag and battery temperature.
- `device.temperature_c` and `device.thermal_zones`: CPU/SoC temperature and
  thermal zone readings.
- `device.cpu`: core count, usage percent since the last read, and load average.
- `device.memory`: total, available and swap memory in MB.
- `device.storage`: free and total space in MB for the gateway directory.
- `device.uptime_s`: device uptime in seconds.
- `api`: cloud on/off, routing mode, provider health, and today's token and
  cost budget used and remaining.
- `service_reachability` and `android_probes`: only on the local socket, not
  over the public tunnel.

Missing kernel files return `null`, never a guessed value. The dashboard shows
`—` for missing fields. The phone must run a gateway build that includes
`/v1/telemetry`.

## 6. Local preview

`bash xcore.sh setup` asks for the required Supabase values and the public
HTTPS gateway URL for direct mode. It writes `dashboard/.env.local` with mode 600 and creates
`dashboard-token.json` with mode 600. `xcore dashboard` builds and starts a
local preview on `http://127.0.0.1:3000`; use it to try the UI before you
deploy. A local preview can point at a tunnel URL or at
`http://127.0.0.1:<JARVIS_PORT from env.sh>`. If the local gateway port is busy
and `xcore` picks a new port, it also updates `JARVIS_GATEWAY_URL` in
`dashboard/.env.local`.

For local development use `cd dashboard && npm run dev`.

## 7. Common problems

- **`Direct mode is off`**: `JARVIS_GATEWAY_URL` or `JARVIS_GATEWAY_TOKEN` is
  missing in Vercel. Add both and redeploy.
- **`Gateway unreachable` (502)**: the tunnel is down, the URL changed after a
  phone reboot, or the phone gateway is stopped. Check
  `http://127.0.0.1:8765/v1/status` on the phone and restart the tunnel.
- **`Access denied`**: the signed-in Supabase user is not `OWNER_ID`.
- **Chat times out**: check that the phone gateway is awake and the tunnel
  stayed up. Direct cloud replies have a 15 second provider timeout on the
  gateway and 30 seconds for the Vercel route.
- **Supabase errors**: confirm both SQL migrations ran and the anon key belongs
  to the same project URL.

## Host evidence

`cd dashboard && npm run build` passed with Next.js 16.5.1, Tailwind CSS 4,
shadcn/ui components and Recharts. Earlier `npx playwright test direct.spec.ts`
passed on the host against a temporary gateway, SQLite database and local
Supabase-compatible auth fixture. After the Conversations, Memory chunks,
Queue, Voice and Workers/Nodes views were added, the build passed but
Playwright could not rerun because Chromium is not installed in this
environment; those new views were not viewed in a browser.

Not verified here: a live Vercel deployment, a live Supabase project, a live
Cloudflare Tunnel or Tailscale Funnel on the A10, and A10 RAM use with the
tunnel. Measure those on the real account and phone.
