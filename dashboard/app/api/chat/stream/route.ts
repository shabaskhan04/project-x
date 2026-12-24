// Streamed chat proxy: the browser gets an owner-authenticated SSE stream
// from the gateway without ever seeing the gateway token. Closing the browser
// request aborts the upstream fetch, which closes the gateway stream and stops
// any outbound provider stream.
export const dynamic = "force-dynamic";
export const maxDuration = 60;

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

export async function POST(request: Request) {
  const token = (request.headers.get("authorization") ?? "").replace(
    /^Bearer /,
    "",
  );
  if (!(await isOwner(token))) {
    return Response.json({ error: "denied" }, { status: 401 });
  }
  const url = process.env.JARVIS_GATEWAY_URL;
  const key = process.env.JARVIS_GATEWAY_TOKEN;
  if (!url || !key) {
    return Response.json({ error: "direct mode is off" }, { status: 503 });
  }
  let body: { text?: unknown };
  try {
    body = await request.json();
  } catch {
    return Response.json({ error: "bad request" }, { status: 400 });
  }
  const text = typeof body.text === "string" ? body.text.trim() : "";
  if (!text || text.length > 1000) {
    return Response.json({ error: "bad request" }, { status: 400 });
  }
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 120000);
  request.signal.addEventListener("abort", () => controller.abort());
  try {
    const upstream = await fetch(url.replace(/\/$/, "") + "/v1/chat/stream", {
      method: "POST",
      headers: {
        Authorization: "Bearer " + key,
        "Content-Type": "application/json",
      },
      body: JSON.stringify({ text }),
      signal: controller.signal,
      cache: "no-store",
    });
    if (!upstream.ok || !upstream.body) {
      clearTimeout(timer);
      const detail = await upstream.text().catch(() => "");
      return new Response(detail.slice(0, 2000) || "gateway error", {
        status: upstream.status || 502,
        headers: {
          "content-type": "application/json",
          "cache-control": "no-store",
        },
      });
    }
    return new Response(upstream.body, {
      status: 200,
      headers: {
        "content-type": "text/event-stream; charset=utf-8",
        "cache-control": "no-store",
        "x-accel-buffering": "no",
      },
    });
  } catch {
    clearTimeout(timer);
    return Response.json(
      { error: "gateway unreachable" },
      { status: 502, headers: { "cache-control": "no-store" } },
    );
  }
}
