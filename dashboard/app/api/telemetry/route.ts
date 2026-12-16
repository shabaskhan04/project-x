// Telemetry: one owner-only request that reads every allowlisted read-only
// gateway endpoint. The browser never sees the gateway token. On Vercel,
// JARVIS_GATEWAY_URL is the public HTTPS tunnel URL to the phone.
export const dynamic = "force-dynamic";
export const maxDuration = 30;

const LIMIT = 65536;
const PATHS = [
  "/v1/status",
  "/v1/doctor",
  "/v1/telemetry",
  "/v1/settings",
  "/v1/nodes",
  "/v1/jobs",
  "/v1/workers",
  "/v1/patches",
  "/v1/decisions",
  "/v1/conflicts",
  "/v1/integrations",
  "/v1/tasks",
  "/v1/providers",
  "/v1/routing",
  "/v1/embedding",
  "/v1/models",
  "/v1/google/accounts",
  "/v1/indexing",
  "/v1/reminders",
  "/v1/schedules",
  "/v1/brief",
  "/v1/workflows",
  "/v1/backup/status",
];

async function isOwner(token: string): Promise<boolean> {
  const url = process.env.SUPABASE_URL;
  const anon = process.env.SUPABASE_ANON_KEY;
  const owner = process.env.OWNER_ID;
  if (!url || !anon || !owner || !token) return false;
  try {
    const response = await fetch(new URL("/auth/v1/user", url), {
      headers: { apikey: anon, Authorization: "Bearer " + token },
      signal: AbortSignal.timeout(10000),
      cache: "no-store",
    });
    if (!response.ok) return false;
    const user = await response.json();
    return user?.id === owner;
  } catch {
    return false;
  }
}

function bearer(request: Request): string {
  return (request.headers.get("authorization") ?? "").replace(/^Bearer /, "");
}

async function read(
  base: string,
  token: string,
  path: string,
): Promise<{ status: number; ok: boolean; data?: unknown; error?: string }> {
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      const response = await fetch(base + path, {
        headers: {
          Authorization: "Bearer " + token,
          "Content-Type": "application/json",
        },
        signal: AbortSignal.timeout(5000),
        cache: "no-store",
      });
      // The gateway has 16 request slots. Retry once when a burst fills them.
      if (response.status === 429 && attempt === 0) {
        await new Promise((r) => setTimeout(r, 250));
        continue;
      }
      const text = (await response.text()).slice(0, LIMIT);
      let data: unknown = text;
      try {
        data = JSON.parse(text);
      } catch {
        // Keep the raw text when the gateway does not return JSON.
      }
      return {
        status: response.status,
        ok: response.ok,
        data,
        error: response.ok ? undefined : "Gateway returned " + response.status,
      };
    } catch {
      return { status: 502, ok: false, error: "Gateway unreachable" };
    }
  }
  return { status: 429, ok: false, error: "Gateway busy" };
}

export async function GET(request: Request) {
  if (!(await isOwner(bearer(request)))) {
    return Response.json({ error: "denied" }, { status: 401 });
  }
  const url = process.env.JARVIS_GATEWAY_URL;
  const token = process.env.JARVIS_GATEWAY_TOKEN;
  if (!url || !token) {
    return Response.json(
      { error: "direct mode is off" },
      { status: 503, headers: { "cache-control": "no-store" } },
    );
  }
  const base = url.replace(/\/$/, "");
  const key = token;
  const results: [string, Awaited<ReturnType<typeof read>>][] = [];
  let next = 0;
  // Read in small batches so the phone gateway stays inside its 16 slots.
  async function worker() {
    while (next < PATHS.length) {
      const path = PATHS[next++];
      if (!path) break;
      results.push([path, await read(base, key, path)]);
    }
  }
  await Promise.all(Array.from({ length: 6 }, worker));
  return Response.json(
    {
      fetched_at: new Date().toISOString(),
      endpoints: Object.fromEntries(results),
    },
    { headers: { "cache-control": "no-store" } },
  );
}
