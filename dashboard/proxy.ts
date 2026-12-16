import { NextRequest, NextResponse } from "next/server";
export function proxy(request: NextRequest) {
  const nonce = Buffer.from(crypto.randomUUID()).toString("base64");
  const origin = new URL(process.env.SUPABASE_URL!).origin;
  if (!origin.startsWith("https://") && origin !== "http://127.0.0.1:54321")
    throw Error("Invalid project");
  // Scripts stay nonce-only. Inline style attributes are allowed for charts
  // and progress bars; they cannot run code.
  const policy = `default-src 'none'; script-src 'nonce-${nonce}' 'strict-dynamic'; style-src 'self' 'unsafe-inline'; connect-src 'self' ${origin}; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`;
  const headers = new Headers(request.headers);
  headers.set("Content-Security-Policy", policy);
  const response = NextResponse.next({ request: { headers } });
  response.headers.set("Content-Security-Policy", policy);
  response.headers.set("Referrer-Policy", "no-referrer");
  response.headers.set("X-Content-Type-Options", "nosniff");
  return response;
}
export const config = { matcher: "/" };
