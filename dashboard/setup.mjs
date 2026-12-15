import { writeFileSync } from "node:fs";
const url = "http://127.0.0.1:54321",
  anon = process.env.ANON_KEY;
if (!anon) throw Error("Local anon key required");
const users = [];
for (let i = 0; i < 2; i++) {
  const email = crypto.randomUUID() + "@example.com",
    password = crypto.randomUUID();
  const r = await fetch(url + "/auth/v1/signup", {
    method: "POST",
    headers: { apikey: anon, "Content-Type": "application/json" },
    body: JSON.stringify({ email, password }),
  });
  const data = await r.json();
  if (!data.access_token) throw Error("Local signup failed");
  users.push({ email, password, id: data.user.id, token: data.access_token });
}
writeFileSync(".env.fixture", JSON.stringify({ url, anon, users }), {
  mode: 0o600,
  flag: "wx",
});
writeFileSync(
  ".env.local",
  "SUPABASE_URL=" +
    url +
    "\nSUPABASE_ANON_KEY=" +
    anon +
    "\nOWNER_ID=" +
    users[0].id +
    "\n",
  { mode: 0o600, flag: "wx" },
);
