// Direct mode: show real task state from the phone gateway.
// The browser never sees the gateway token. The Supabase session proves the
// caller is the owner, then this server route calls the gateway.
// On Vercel, JARVIS_GATEWAY_URL is the public HTTPS tunnel URL to the phone.
export const dynamic = "force-dynamic";
export const maxDuration = 30;

const LIMIT = 65536;
const ACTIONS = new Set(["cancel", "resume", "approve"]);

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

async function call(path: string, method: "GET" | "POST"): Promise<Response> {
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
      body: method === "POST" ? "{}" : undefined,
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
  return call("/v1/tasks", "GET");
}

export async function POST(request: Request) {
  if (!(await isOwner(bearer(request)))) {
    return Response.json({ error: "denied" }, { status: 401 });
  }
  let body: { id?: unknown; action?: unknown };
  try {
    body = await request.json();
  } catch {
    return Response.json({ error: "bad request" }, { status: 400 });
  }
  const id = body.id;
  const action = body.action;
  if (
    typeof id !== "number" ||
    !Number.isSafeInteger(id) ||
    id <= 0 ||
    typeof action !== "string" ||
    !ACTIONS.has(action)
  ) {
    return Response.json({ error: "bad request" }, { status: 400 });
  }
  return call(`/v1/tasks/${id}/${action}`, "POST");
}
