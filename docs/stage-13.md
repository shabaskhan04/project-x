# Owner dashboard

Use Node 22.13+ and Chromium at /usr/bin/chromium. Run a production build with HTTPS, set SUPABASE_URL to the project origin, SUPABASE_ANON_KEY to its public key, and OWNER_ID to the one permitted Auth UUID. Use a private project with signup disabled after provisioning. Deploy dashboard/ as a Next.js app with npm run build and npm start. Apply both SQL migrations first. Never provide a service role key. The UUID restricts the UI. RLS independently limits every authenticated account to its own rows. Sign out clears the local session. Issued tokens remain valid until expiry.

## Clean local verification

Use a disposable checkout with no dashboard/.env files and free Supabase ports. From the repository root with Docker available run

```bash
scripts/check.sh
root=$PWD
tmp=$(mktemp -d)
cd "$tmp"
npx --yes supabase@2.76.15 init
mkdir -p supabase/migrations
cp "$root"/supabase/migrations/*.sql supabase/migrations/
npx --yes supabase@2.76.15 start -x studio,imgproxy,edge-runtime,logflare,vector,supavisor,mailpit,postgres-meta >/dev/null
export ANON_KEY=$(npx --yes supabase@2.76.15 status -o env | sed -n 's/^ANON_KEY="\(.*\)"$/\1/p')
cd "$root/dashboard"
npm ci
node setup.mjs
bash verify.sh
cd "$tmp"
npx --yes supabase@2.76.15 stop --no-backup
```

setup.mjs creates two disposable accounts and private ignored fixture files. Discard both .env.fixture and .env.local after testing. Never deploy these files. verify.sh starts a loopback server on 18713, runs Playwright, and checks Lighthouse performance and accessibility on the public login page.

## Vercel hosting and UI stack

The dashboard is hosted on Vercel. The phone runs only the gateway API; the
dashboard server does not run on the A10. See
[VERCEL_DASHBOARD.md](VERCEL_DASHBOARD.md) for deployment, the Supabase
variables and the HTTPS tunnel to the gateway.

The UI uses Next.js App Router, Tailwind CSS 4, shadcn/ui components (Radix,
`class-variance-authority`, `tailwind-merge`, `lucide-react`) and Recharts for
the Overview charts. `/api/direct` and `/api/tasks` keep the gateway token on
the server and allow 30 seconds for a cloud reply through the tunnel.

The **Telemetry** page shows all phone report groups, heartbeats, snapshots,
recent relay requests, raw JSON for every read-only gateway endpoint, and
**Device telemetry** from `GET /v1/telemetry`: battery, temperature, CPU,
memory, storage, uptime and API budget/health. `/api/telemetry` reads the
gateway in small batches to stay inside its request slots.

## Direct task view (optional)

Set `JARVIS_GATEWAY_URL` and `JARVIS_GATEWAY_TOKEN` on the dashboard server to
show real task state. On Vercel, use the public HTTPS tunnel URL to the phone.
The token stays on the server. `app/api/tasks/route.ts` checks the Supabase
session against `OWNER_ID`, then calls the gateway. The `Tasks` page lists
status, kind, channel, approval count, next action and result, and sends
`cancel`, `resume` or `approve`. If the variables are unset, the route answers
503 and the page says direct mode is off. The phone must be reachable from the
dashboard server. Use a private network or a tunnel, and keep the token out of
the browser and the repository.

Host check with a local fake auth and gateway: no token and a bad token return
401, the owner token lists tasks with 200, approve returns 200 and a bad action
returns 400. A live Supabase session and a real phone gateway were not used.
The Tasks page was built but not viewed in a browser.

## Data contract

The browser reads Stage 12 devices, heartbeats and snapshot metadata. All other views require a producer. dashboard.spec.ts demonstrates a fake agent. The Stage 12 worker cannot service this mailbox. The browser must have connectivity to queue work while the phone is offline. There is no direct connection mode.

Use app/crypto.ts with a separate high-entropy dashboard passphrase and device UUID. Use seal for each box with fresh nonce. Publish dashboard_reports with context report and JSON mapping the group names in app/dashboard.tsx to arrays of up to 500 display strings. Update updated_at on every publication. Include only non-secret data. For dashboard_mail decrypt with context kind/id. An ask contains a JSON string. Edits carry group, index, previous and value. A consumer must validate ownership, reject stale edits and unauthorized changes, deduplicate IDs and treat all fields as data. Write a plain text answer sealed with context result/id to dashboard_results and republish changed reports. The browser polls every four seconds and shows the latest 30 requests and snapshots. Missing results remain pending.

Vault uses a separate local JSON object mapping exact labels to hex boxes. Provision offline with derive(JSON.stringify([passphrase,pin]),"vault/"+deviceUUID+"/"+label) using string inputs and seal with context "vault/"+label. Use a strong independent passphrase because offline guessing is possible. Labels are readable on disk. No automatic export from phone storage is provided. Never upload the file or paste secrets into request fields.
