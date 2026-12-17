import { test, expect } from "@playwright/test";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { createServer, type Server } from "node:http";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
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
      JARVIS_WORKER_REPOS: join(dir, "repo"),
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
    mkdirSync(join(dir, "repo"), { recursive: true });
    const token = spawnSync(
      join(process.cwd(), "..", "target", "debug", "jarvis"),
      ["token", "new", "--scope", "admin,tasks,status,chat,time,memory:read,memory:write,worker"],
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

    // Authenticated dashboard transport and owner-only rejection.
    const ownerHeaders = { Authorization: "Bearer " + TOKEN };
    const postHeaders = { ...ownerHeaders, "Content-Type": "application/json" };
    expect((await fetch("http://127.0.0.1:18714/api/tasks")).status).toBe(401);
    expect(
      (await fetch("http://127.0.0.1:18714/api/direct?path=/v1/status")).status,
    ).toBe(401);
    async function directGet(path: string) {
      const response = await fetch(
        "http://127.0.0.1:18714/api/direct?path=" + encodeURIComponent(path),
        { headers: ownerHeaders },
      );
      return { status: response.status, body: await response.json() };
    }
    async function directCall(
      method: "POST" | "DELETE" | "PUT",
      path: string,
      body: unknown,
    ) {
      const response = await fetch("http://127.0.0.1:18714/api/direct", {
        method: "POST",
        headers: postHeaders,
        body: JSON.stringify({ path, method, body }),
      });
      return { status: response.status, body: await response.json() };
    }
    async function gatewayCall(path: string, body: unknown) {
      const response = await fetch("http://127.0.0.1:18765" + path, {
        method: "POST",
        headers: { ...postHeaders, Authorization: "Bearer " + gatewayToken },
        body: JSON.stringify(body),
      });
      return { status: response.status, body: await response.json() };
    }
    async function tasksCall(body?: unknown) {
      const response = await fetch("http://127.0.0.1:18714/api/tasks", {
        method: body ? "POST" : "GET",
        headers: body ? postHeaders : ownerHeaders,
        body: body ? JSON.stringify(body) : undefined,
      });
      return { status: response.status, body: await response.json() };
    }

    // Read-only visibility routes are allowlisted; unknown paths stay refused.
    for (const path of [
      "/v1/turns",
      "/v1/memory/chunks",
      "/v1/queue",
      "/v1/voice/status",
      "/v1/nodes",
    ]) {
      const allowed = await directGet(path);
      expect(allowed.status, path).toBe(200);
      expect(JSON.stringify(allowed.body)).not.toContain(gatewayToken);
    }
    expect((await directGet("/v1/vault")).status).toBe(400);
    expect(
      (await directCall("POST", "/v1/queue/999999/cancel", {})).status,
    ).toBe(404);

    // Dashboard tasks: create, inspect, approve, deny, cancel, resume, progress.
    const approval = await directCall("POST", "/v1/tasks", {
      title: "approve me",
      kind: "review",
      approval: true,
    });
    expect(approval.status).toBe(200);
    const approvalId = approval.body.id as number;
    const listed = await tasksCall();
    expect(listed.status).toBe(200);
    expect(JSON.stringify(listed.body)).toContain("approve me");
    expect((await tasksCall({ id: approvalId, action: "approve" })).status).toBe(200);
    const approved = await directGet(`/v1/tasks/${approvalId}`);
    expect(approved.body.status).toBe("running");
    const denied = await directCall("POST", "/v1/tasks", {
      title: "deny me",
      kind: "review",
      approval: true,
    });
    expect((await tasksCall({ id: denied.body.id, action: "cancel" })).status).toBe(200);
    expect((await directGet(`/v1/tasks/${denied.body.id}`)).body.status).toBe("cancelled");
    const cancelled = await directCall("POST", "/v1/tasks", { title: "cancel me" });
    expect((await tasksCall({ id: cancelled.body.id, action: "cancel" })).status).toBe(200);
    expect((await directGet(`/v1/tasks/${cancelled.body.id}`)).body.status).toBe("cancelled");
    const resumed = await directCall("POST", "/v1/tasks", {
      title: "resume me",
      kind: "chat",
    });
    expect((await tasksCall({ id: resumed.body.id, action: "cancel" })).status).toBe(200);
    expect((await tasksCall({ id: resumed.body.id, action: "resume" })).status).toBe(200);
    expect((await directCall("POST", "/v1/tasks/run", {})).status).toBe(200);
    expect((await directGet(`/v1/tasks/${resumed.body.id}`)).body.status).toBe("done");
    const progress = await directCall("POST", "/v1/tasks", {
      title: "progress me",
      kind: "review",
      approval: true,
    });
    expect(
      (
        await directCall("POST", `/v1/tasks/${progress.body.id}/checkpoint`, {
          checkpoint: "halfway done",
        })
      ).status,
    ).toBe(200);
    expect((await directGet(`/v1/tasks/${progress.body.id}`)).body.checkpoint).toBe(
      "halfway done",
    );
    await tasksCall({ id: progress.body.id, action: "cancel" });
    const pendingUi = await directCall("POST", "/v1/tasks", {
      title: "pending ui",
      kind: "review",
      approval: true,
    });
    await page.getByRole("button", { name: "Approvals", exact: true }).click();
    await expect(page.getByText("pending ui", { exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Progress", exact: true }).click();
    await expect(page.getByText("resume me", { exact: true })).toBeVisible();

    // Personal memory, correction, provenance and decision history through chat.
    await page.getByRole("button", { name: "Chat", exact: true }).click();
    async function say(text: string, expected: string) {
      await page.getByLabel("Question").fill(text);
      await page.getByRole("button", { name: "Send", exact: true }).click();
      await expect(page.getByText(expected, { exact: false }).first()).toBeVisible({
        timeout: 15000,
      });
    }
    await say("i live in Pune", "Got it.");
    await say("decide database for project-x because it must work offline", "Decision recorded.");
    await say("what is my city?", "user city: Pune");
    await say("correct my city to Mumbai", "Corrected.");
    await say("what is my city?", "user city: Mumbai");
    const fact = await directGet("/v1/facts/user/city");
    expect(fact.status).toBe(200);
    expect(fact.body.value).toBe("Mumbai");
    const decisions = await directGet("/v1/decisions");
    expect(decisions.status).toBe(200);
    expect(JSON.stringify(decisions.body)).toContain("project-x");
    await page.getByRole("button", { name: "Decisions", exact: true }).click();
    await expect(page.getByText("project-x", { exact: false }).first()).toBeVisible();
    await page.getByRole("button", { name: "Memory", exact: true }).click();
    await expect(page.getByText("Search memory", { exact: true })).toBeVisible();
    await expect(page.getByText("Memory chunks", { exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Conversations", exact: true }).click();
    await expect(
      page.getByText("Shared", { exact: false }).first(),
    ).not.toBeVisible();
    await expect(page.getByText("Newest first", { exact: false })).toBeVisible();
    await page.getByRole("button", { name: "Queue", exact: true }).click();
    await expect(page.getByText("Cloud queue", { exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Voice", exact: true }).click();
    await expect(page.getByText("Voice status", { exact: true })).toBeVisible();

    // Local model lifecycle through the authenticated dashboard transport.
    const modelFile = join(dir, "tiny.gguf");
    writeFileSync(modelFile, "GGUF-test");
    expect(
      (await directCall("POST", "/v1/models", { name: "tiny", path: modelFile })).status,
    ).toBe(200);
    expect(JSON.stringify((await directGet("/v1/models")).body)).toContain("tiny");
    expect(
      (await directCall("POST", "/v1/models/enable", { name: "tiny", enabled: true })).status,
    ).toBe(200);
    expect(
      (await directCall("DELETE", "/v1/models", { name: "tiny" })).status,
    ).toBe(200);
    expect(JSON.stringify((await directGet("/v1/models")).body)).not.toContain("tiny");

    // Embedding index exists and is visible to the dashboard.
    const indexes = await directGet("/v1/indexing");
    expect(indexes.status).toBe(200);
    expect(JSON.stringify(indexes.body)).toContain("fake384-v1");

    // Google accounts: consent URL creation without tokens; empty account list.
    const consent = await directCall("POST", "/v1/google/authorize", {
      client_id: "test.apps.googleusercontent.com",
      redirect_uri: "http://127.0.0.1:8766/callback",
      scopes: "openid email https://www.googleapis.com/auth/calendar",
    });
    expect(consent.status).toBe(200);
    expect(JSON.stringify(consent.body)).toContain("accounts.google.com");
    const accounts = await directGet("/v1/google/accounts");
    expect(accounts.status).toBe(200);
    expect(accounts.body.items).toEqual([]);

    // Worker job: approve, lease, progress, fenced complete with patch, reject patch.
    const coding = await directCall("POST", "/v1/tasks", {
      kind: "coding",
      title: "worker job",
      job: { repo: join(dir, "repo"), task: "fix the bug" },
    });
    expect(coding.status).toBe(200);
    expect(coding.body.status).toBe("waiting_approval");
    expect((await tasksCall({ id: coding.body.id, action: "approve" })).status).toBe(200);
    expect((await gatewayCall("/v1/workers/register", { name: "laptop" })).status).toBe(200);
    expect((await gatewayCall("/v1/workers/heartbeat", { name: "laptop" })).status).toBe(200);
    const lease = await gatewayCall("/v1/workers/lease", {
      name: "laptop",
      lease_seconds: 60,
    });
    expect(lease.status).toBe(200);
    expect(lease.body.task.id).toBe(coding.body.id);
    expect(
      (
        await gatewayCall("/v1/workers/progress", {
          name: "laptop",
          task_id: coding.body.id,
          note: "half done",
        })
      ).status,
    ).toBe(200);
    expect(
      (
        await gatewayCall("/v1/workers/complete", {
          name: "laptop",
          task_id: coding.body.id,
          status: "done",
          result: "worker finished",
          attempt_id: lease.body.attempt_id,
          fence: lease.body.fence,
          patch: "diff --git a/app.txt b/app.txt\n+fixed\n",
        })
      ).status,
    ).toBe(200);
    expect((await directGet(`/v1/tasks/${coding.body.id}`)).body.status).toBe("done");
    const patches = await directGet("/v1/patches");
    expect(patches.status).toBe(200);
    const patch = patches.body.items[0];
    expect(patch).toBeTruthy();
    expect(JSON.stringify(patch)).toContain("app.txt");
    const rejected = await fetch("http://127.0.0.1:18714/api/direct", {
      method: "POST",
      headers: postHeaders,
      body: JSON.stringify({ id: patch.id, action: "reject" }),
    });
    expect(rejected.status).toBe(200);
    await page.getByRole("button", { name: "Workers", exact: true }).click();
    await expect(page.getByText("laptop", { exact: true }).first()).toBeVisible();
    await page.getByRole("button", { name: "Patches", exact: true }).click();
    await expect(page.getByText("app.txt", { exact: false }).first()).toBeVisible();

    // Backup status and device status report real gateway state.
    const backupStatus = await directGet("/v1/backup/status");
    expect(backupStatus.status).toBe(200);
    expect(backupStatus.body).toBeTruthy();
    const device = await directGet("/v1/status");
    expect(device.status).toBe(200);
    expect(device.body.status).toBe("ready");

    // Restart the gateway on the same SQLite database. The task, provider and
    // personal memory must survive, and the dashboard must reconnect.
    gateway.kill("SIGTERM");
    await new Promise((r) => setTimeout(r, 1000));
    gateway = startGateway(dir);
    await waitFor("http://127.0.0.1:18765/v1/status");
    await login();
    await page.getByRole("button", { name: "Tasks", exact: true }).click();
    await expect(page.getByText("calculate 4 / 2", { exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Providers", exact: true }).click();
    await expect(page.locator("article strong").filter({ hasText: "groq" }).first()).toBeVisible();
    const afterFact = await directGet("/v1/facts/user/city");
    expect(afterFact.status).toBe(200);
    expect(afterFact.body.value).toBe("Mumbai");
    expect(JSON.stringify((await directGet("/v1/decisions")).body)).toContain("project-x");
  } finally {
    gateway.kill("SIGTERM");
    next?.kill("SIGTERM");
    auth.close();
    if (existsSync(dir)) rmSync(dir, { recursive: true, force: true });
  }
});
