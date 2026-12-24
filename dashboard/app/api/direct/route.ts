// Direct mode: read-only status views and patch decisions from the phone
// gateway. The browser never sees the gateway token. The Supabase session
// proves the caller is the owner, then this server route calls the gateway.
// On Vercel, JARVIS_GATEWAY_URL is the public HTTPS tunnel URL to the phone.
export const dynamic = "force-dynamic";
// Allow a cloud reply that goes Vercel -> tunnel -> phone -> provider.
export const maxDuration = 30;

const LIMIT = 65536;
const GET_PATHS = new Set([
  "/v1/status",
  "/v1/doctor",
  "/v1/turns",
  "/v1/memory/chunks",
  "/v1/queue",
  "/v1/voice/status",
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
  "/v1/cortex/status",
  "/v1/cortex/agents",
  "/v1/cortex/workflows",
  "/v1/cortex/workflow-runs",
  "/v1/cortex/runs",
  "/v1/cortex/proactive",
  "/v1/cortex/peer",
  "/v1/notifications",
  "/v1/devices",
]);

const POST_PATHS = new Set([
  "/v1/chat",
  "/v1/tasks",
  "/v1/tasks/run",
  "/v1/tasks/prune",
  "/v1/providers",
  "/v1/providers/test",
  "/v1/providers/enable",
  "/v1/routing",
  "/v1/route",
  "/v1/models",
  "/v1/models/enable",
  "/v1/models/test",
  "/v1/embedding",
  "/v1/indexing",
  "/v1/google/authorize",
  "/v1/google/complete",
  "/v1/google/disconnect",
  "/v1/google/call",
  "/v1/reminders",
  "/v1/schedules",
  "/v1/brief",
  "/v1/patches/decide",
  "/v1/admin/sync",
  "/v1/admin/backup",
  "/v1/admin/restore",
  "/v1/cortex/graph",
  "/v1/cortex/sync",
  "/v1/cortex/workflows/run",
  "/v1/cortex/workflows/save",
  "/v1/cortex/agent/run",
  "/v1/cortex/agent/cancel",
  "/v1/cortex/proactive",
  "/v1/cortex/peer",
  "/v1/notifications/ack",
  "/v1/devices",
]);

function taskAction(path: string): boolean {
  return /^\/v1\/tasks\/\d+\/(cancel|resume|approve|checkpoint)$/.test(path);
}

function queueAction(path: string): boolean {
  return /^\/v1\/queue\/\d+\/cancel$/.test(path);
}

function factPath(path: string): boolean {
  return /^\/v1\/facts\/[A-Za-z0-9_-]{1,64}\/[A-Za-z0-9_-]{1,64}$/.test(path);
}

function taskPath(path: string): boolean {
  return /^\/v1\/tasks\/\d+$/.test(path);
}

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

function gateway(): { url: string; token: string } | null {
  const url = process.env.JARVIS_GATEWAY_URL;
  const token = process.env.JARVIS_GATEWAY_TOKEN;
  if (!url || !token) return null;
  return { url: url.replace(/\/$/, ""), token };
}

async function call(
  path: string,
  method: "GET" | "POST" | "PUT" | "DELETE",
  body?: unknown,
): Promise<Response> {
  const g = gateway();
  if (!g) {
    return Response.json(
      { error: "direct mode is off" },
      { status: 503, headers: { "cache-control": "no-store" } },
    );
  }
  try {
    const response = await fetch(g.url + path, {
      method,
      headers: {
        Authorization: "Bearer " + g.token,
        "Content-Type": "application/json",
      },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(25000),
      cache: "no-store",
    });
    const text = (await response.text()).slice(0, LIMIT);
    return new Response(text, {
      status: response.status,
      headers: {
        "content-type": "application/json",
        "cache-control": "no-store",
      },
    });
  } catch {
    return Response.json(
      { error: "gateway unreachable" },
      { status: 502, headers: { "cache-control": "no-store" } },
    );
  }
}

function bearer(request: Request): string {
  return (request.headers.get("authorization") ?? "").replace(/^Bearer /, "");
}

export async function GET(request: Request) {
  if (!(await isOwner(bearer(request)))) {
    return Response.json({ error: "denied" }, { status: 401 });
  }
  const path = new URL(request.url).searchParams.get("path") ?? "";
  if (!GET_PATHS.has(path) && !factPath(path) && !taskPath(path)) {
    return Response.json({ error: "bad request" }, { status: 400 });
  }
  return call(path, "GET");
}

export async function POST(request: Request) {
  if (!(await isOwner(bearer(request)))) {
    return Response.json({ error: "denied" }, { status: 401 });
  }
  let body: {
    id?: unknown;
    action?: unknown;
    path?: unknown;
    method?: unknown;
    body?: unknown;
    text?: unknown;
    key?: unknown;
  };
  try {
    body = await request.json();
  } catch {
    return Response.json({ error: "bad request" }, { status: 400 });
  }
  if (typeof body.path === "string" && body.path !== "/v1/chat" && body.path !== "/v1/facts/delete") {
    const method = body.method === "PUT" ? "PUT" : body.method === "DELETE" ? "DELETE" : "POST";
    if (!POST_PATHS.has(body.path) && !taskAction(body.path) && !queueAction(body.path)) {
      return Response.json({ error: "bad request" }, { status: 400 });
    }
    return call(body.path, method, body.body);
  }
  if (body.path === "/v1/chat") {
    const text = typeof body.text === "string" ? body.text.trim() : "";
    if (!text || text.length > 1000) {
      return Response.json({ error: "bad request" }, { status: 400 });
    }
    return call("/v1/chat", "POST", { text });
  }
  if (body.path === "/v1/facts/delete") {
    const key = body.key;
    if (typeof key !== "string" || !/^[A-Za-z0-9_-]{1,64}$/.test(key)) {
      return Response.json({ error: "bad request" }, { status: 400 });
    }
    return call("/v1/facts/user/" + key, "DELETE");
  }
  const id = body.id;
  const action = body.action;
  if (
    typeof id !== "number" ||
    !Number.isSafeInteger(id) ||
    id <= 0 ||
    (action !== "approve" && action !== "reject")
  ) {
    return Response.json({ error: "bad request" }, { status: 400 });
  }
  return call("/v1/patches/decide", "POST", { id, action });
}
