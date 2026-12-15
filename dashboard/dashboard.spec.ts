import { test, expect } from "@playwright/test";
import { readFileSync } from "node:fs";
import { derive, seal, openBox } from "./app/crypto";
test.use({ launchOptions: { executablePath: "/usr/bin/chromium" } });
test("owner mailbox, offline queue, encrypted reports and inert text", async ({
  page,
}) => {
  test.setTimeout(90000);
  const { users, url, anon } = JSON.parse(readFileSync(".env.fixture", "utf8"));
  const device_id = crypto.randomUUID();
  async function db(path: string, body?: unknown, i = 0) {
    const r = await fetch(url + "/rest/v1/" + path, {
      method: body ? "POST" : "GET",
      headers: {
        apikey: anon,
        Authorization: "Bearer " + users[i].token,
        "Content-Type": "application/json",
      },
      body: JSON.stringify(body),
    });
    if (!r.ok) throw Error("database " + r.status);
    return body ? null : r.json();
  }
  const pass = crypto.randomUUID(),
    key = await derive(pass, device_id);
  const attack = '<img src=x onerror="window.pwned=true">';
  await db("devices", { device_id, name: "Primary" });
  await db("dashboard_reports", {
    device_id,
    box: seal(
      key,
      "report",
      JSON.stringify({ Facts: [attack], Chunks: ["note"] }),
    ),
  });
  expect(await db("dashboard_reports", undefined, 1)).toEqual([]);
  await expect(
    db("dashboard_reports", { user_id: users[0].id, device_id, box: "bad" }, 1),
  ).rejects.toThrow();
  await page.goto("http://127.0.0.1:18713");
  const click = (name: string) =>
    page.getByRole("button", { name, exact: true }).click();
  for (const i of [1, 0]) {
    await page.getByLabel("Email").fill(users[i].email);
    await page.getByLabel("Password").fill(users[i].password);
    await click("Sign in");
    if (i) await expect(page.getByText("Access denied")).toBeVisible();
  }
  await page.getByLabel("Device").selectOption(device_id);
  await page.getByLabel("Dashboard passphrase").fill(pass);
  await click("Unlock");
  await click("Memory");
  await expect(page.getByText(attack, { exact: true })).toBeVisible();
  await click("Chat");
  await page.getByLabel("Question").fill("hello");
  await click("Send");
  await expect(page.getByText("pending", { exact: true })).toBeVisible();
  const [mail] = await db("dashboard_mail?device_id=eq." + device_id);
  expect(openBox(key, "ask/" + mail.id, mail.box)).toBe('"hello"');
  expect(await db("dashboard_mail", undefined, 1)).toEqual([]);
  await db("dashboard_results", {
    device_id,
    id: mail.id,
    box: seal(key, "result/" + mail.id, attack),
  });
  await expect(page.getByText(attack, { exact: true })).toBeVisible({
    timeout: 10000,
  });
  expect(await page.evaluate(() => Reflect.has(window, "pwned"))).toBe(false);

  await click("Vault");
  const pin = "482061";
  const vaultKey = await derive(
    JSON.stringify([pass, pin]),
    "vault/" + device_id + "/demo",
  );
  const box = seal(vaultKey, "vault/demo", crypto.randomUUID());
  vaultKey.fill(0);
  await page
    .getByLabel("Local vault file")
    .setInputFiles({
      name: "demo.json",
      mimeType: "application/json",
      buffer: Buffer.from(JSON.stringify({ demo: box })),
    });
  for (const attempt of ["0000", pin]) {
    await page.getByLabel("Vault passphrase").fill(pass);
    await page.getByLabel("Owner PIN").fill(attempt);
    await click("Reveal");
    if (attempt !== pin)
      await expect(page.getByText("Cannot open this item")).toBeVisible({
        timeout: 15000,
      });
  }
  await page.getByRole("button", { name: "Hide" }).click({ timeout: 15000 });
});
