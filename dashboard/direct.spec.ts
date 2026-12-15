import { test, expect } from "@playwright/test";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { createServer, type Server } from "node:http";
import { mkdtempSync, rmSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

// End-to-end direct mode against a real temporary gateway and SQLite database.
// A local Supabase-compatible auth fixture proves the owner session. No live
// service, credential or fake task result is used.

const OWNER = "11111111-1111-4111-8111-111111111111";
const TOKEN = "owner-token";

function authServer(): Promise<Server> {
  return new Promise((resolve, reject) => {
    const server = createServer((req, res) => {
      res.setHeader("access-control-allow-origin", "*");
      res.setHeader("access-control-allow-headers", "*");
      res.setHeader("access-control-allow-methods", "GET,POST,OPTIONS");
      if (req.method === "OPTIONS") {
        res.writeHead(204).end();
        return;
      }
      const url = req.url ?? "";
      res.setHeader("content-type", "application/json");
      if (url.startsWith("/auth/v1/token")) {
        res.end(
          JSON.stringify({
            access_token: TOKEN,
            expires_at: Math.floor(Date.now() / 1000) + 3600,
            user: { id: OWNER },
          }),
        );
        return;
      }
      if (url.startsWith("/auth/v1/user")) {
        res.end(JSON.stringify({ id: OWNER }));
        return;
      }
      // No encrypted device report exists. Direct mode must still work.
      res.end("[]");
    });
    server.once("error", reject);
    server.listen(54321, "127.0.0.1", () => resolve(server));
  });
}

async function waitFor(url: string, timeout = 30000) {
  const end = Date.now() + timeout;
  while (Date.now() < end) {
    try {
      const response = await fetch(url);
      if (response.status < 500) return;
    } catch {
      // not ready
    }
    await new Promise((r) => setTimeout(r, 250));
  }
  throw Error("timeout waiting for " + url);
}

function startGateway(dir: string): ChildProcess {
  return spawn(join(process.cwd(), "..", "target", "debug", "jarvis"), ["serve"], {
    cwd: dir,
    env: {
      ...process.env,
      JARVIS_PORT: "18765",
      JARVIS_DELETE_SECONDS: "30",
    },
    stdio: "ignore",
  });
}

test("direct dashboard uses a real gateway and keeps tasks after restart", async ({
  page,
}) => {
  test.setTimeout(120000);
  const dir = mkdtempSync(join(tmpdir(), "projectx-dashboard-"));
  const auth = await authServer();
  let gateway = startGateway(dir);
  let next: ChildProcess | undefined;
  try {
    await waitFor("http://127.0.0.1:18765/v1/status");
    const token = spawnSync(
      join(process.cwd(), "..", "target", "debug", "jarvis"),
      ["token", "new", "--scope", "admin,tasks,status,chat"],
      { cwd: dir, encoding: "utf8" },
    );
    if (token.status !== 0) throw Error("token issue failed: " + token.stderr);
    const gatewayToken = JSON.parse(token.stdout).token as string;
    next = spawn("node_modules/.bin/next", ["start", "-H", "127.0.0.1", "-p", "18714"], {
      cwd: process.cwd(),
      env: {
        ...process.env,
        SUPABASE_URL: "http://127.0.0.1:54321",
        SUPABASE_ANON_KEY: "anon",
        OWNER_ID: OWNER,
        JARVIS_GATEWAY_URL: "http://127.0.0.1:18765",
        JARVIS_GATEWAY_TOKEN: gatewayToken,
      },
      stdio: "ignore",
    });
    await waitFor("http://127.0.0.1:18714");

    async function login() {
      await page.goto("http://127.0.0.1:18714");
      await page.getByLabel("Email").fill("owner@example.com");
      await page.getByLabel("Password").fill("test-password");
      await page.getByRole("button", { name: "Sign in", exact: true }).click();
      await expect(page.getByRole("heading", { name: "Overview" })).toBeVisible();
    }
    await login();

    await page.getByRole("button", { name: "Chat", exact: true }).click();
    await page.getByLabel("Question").fill("calculate 4 / 2");
    await page.getByRole("button", { name: "Send", exact: true }).click();
    await expect(page.getByText("2", { exact: true }).first()).toBeVisible({ timeout: 15000 });

    await page.getByRole("button", { name: "Tasks", exact: true }).click();
    await expect(page.getByText("calculate 4 / 2", { exact: true })).toBeVisible();
    await expect(page.getByText("done", { exact: false }).first()).toBeVisible();

    await page.getByRole("button", { name: "Providers", exact: true }).click();
    await expect(page.getByText("No providers configured")).toBeVisible();
    await page.getByLabel("Name").fill("groq");
    await page.getByLabel("Model").fill("llama-3.1-8b-instant");
    await page.getByLabel("API key (optional)").fill("test-key");
    await page.getByRole("button", { name: "Add", exact: true }).click();
    await expect(page.locator("article strong").filter({ hasText: "groq" }).first()).toBeVisible();
    await expect(page.getByText("key stored", { exact: false })).toBeVisible();

    await page.getByRole("button", { name: "Routing", exact: true }).click();
    await expect(page.getByText("Mode: automatic")).toBeVisible();

    await page.getByRole("button", { name: "Embeddings", exact: true }).click();
    await expect(page.getByText("No embedding indexes")).toBeVisible();
    await page.getByLabel("Provider").last().fill("local");
    await page.getByLabel("Model").last().fill("fake384-v1");
    await page.getByRole("button", { name: "Create", exact: true }).click();
    await expect(page.getByText("local:fake384-v1@1", { exact: false })).toBeVisible();

    await page.getByRole("button", { name: "Google", exact: true }).click();
    await expect(page.getByText("No Google accounts connected")).toBeVisible();

    await page.getByRole("button", { name: "Backup", exact: true }).click();
    await expect(page.getByText("Configured: no")).toBeVisible();

    // Restart the gateway on the same SQLite database. The task and provider
    // must survive, and the dashboard must reconnect.
    gateway.kill("SIGTERM");
    await new Promise((r) => setTimeout(r, 1000));
    gateway = startGateway(dir);
    await waitFor("http://127.0.0.1:18765/v1/status");
    await login();
    await page.getByRole("button", { name: "Tasks", exact: true }).click();
    await expect(page.getByText("calculate 4 / 2", { exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Providers", exact: true }).click();
    await expect(page.locator("article strong").filter({ hasText: "groq" }).first()).toBeVisible();
  } finally {
    gateway.kill("SIGTERM");
    next?.kill("SIGTERM");
    auth.close();
    if (existsSync(dir)) rmSync(dir, { recursive: true, force: true });
  }
});
