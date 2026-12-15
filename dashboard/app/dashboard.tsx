"use client";
import { useEffect, useState } from "react";
import { derive, seal, openBox } from "./crypto";
import Vault from "./vault";

type Device = { device_id: string; name: string };
type Session = { token: string; devices: Device[]; expires: number };
type Mail = {
  id: string;
  kind: string;
  box: string;
  dashboard_results: { box: string } | null;
};
type Snapshot = { revision: number; ts: string; full_snapshot: boolean };
type Report = Record<string, string[]>;
type Api = (path: string, body?: unknown) => Promise<any>;
const pages = [
  "Status",
  "Tasks",
  "Chat",
  "Memory",
  "Vault",
  "Reminders / Schedules",
  "Jobs / Agents",
  "Nodes",
  "Backups",
  "Settings",
];
const groups: Record<string, string[]> = {
  Status: ["Health", "Queues", "Errors"],
  Memory: ["Facts", "Chunks"],
  "Reminders / Schedules": ["Reminders", "Schedules"],
  "Jobs / Agents": ["Progress", "Transcripts"],
  Nodes: ["Nodes"],
  Settings: ["Policies", "MCP servers", "Spend caps"],
};

export default function Dashboard({
  url,
  anon,
  owner,
}: {
  url: string;
  anon: string;
  owner: string;
}) {
  const [session, login] = useState<Session>();
  const [device, select] = useState("");
  const [key, unlock] = useState<Uint8Array>();
  const [busy, wait] = useState(false);
  const [error, fail] = useState("");
  async function request(
    path: string,
    body?: unknown,
    token = session?.token ?? anon,
  ) {
    const response = await fetch(url + path, {
      method: body ? "POST" : "GET",
      body: JSON.stringify(body),
      headers: {
        apikey: anon,
        Authorization: "Bearer " + token,
        "Content-Type": "application/json",
      },
      signal: AbortSignal.timeout(15000),
      redirect: "error",
      cache: "no-store",
      credentials: "omit",
    });
    if (!response.ok) throw Error();
    if (response.status !== 201) return response.json();
  }
  function lock() {
    key?.fill(0);
    unlock(undefined);
    login(undefined);
    select("");
    fail("");
  }
  useEffect(() => {
    if (!session) return;
    const timer = setTimeout(lock, Math.max(0, session.expires - Date.now()));
    window.addEventListener("pagehide", lock);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("pagehide", lock);
    };
  }, [session, key]);
  const api: Api = (path, body) => request("/rest/v1/" + path, body);
  return (
    <>
      {session && (
        <button className="secondary" onClick={lock} disabled={busy}>
          Sign out
        </button>
      )}
      {!session ? (
        <>
          <h1>Owner access</h1>
          <p>Sign in to view your devices and manage queued requests.</p>
          <form
            onSubmit={async (e) => {
              e.preventDefault();
              wait(true);
              fail("");
              const data = new FormData(e.currentTarget);
              e.currentTarget.reset();
              try {
                const auth = await request(
                  "/auth/v1/token?grant_type=password",
                  Object.fromEntries(data),
                );
                if (!owner || auth.user.id !== owner || !auth.access_token)
                  throw Error();
                const devices = await request(
                  "/rest/v1/devices?select=device_id,name&limit=100",
                  undefined,
                  auth.access_token,
                );
                login({
                  token: auth.access_token,
                  devices,
                  expires: auth.expires_at * 1000,
                });
              } catch {
                fail("Access denied");
              } finally {
                wait(false);
              }
            }}
          >
            <label>
              Email
              <input
                name="email"
                type="email"
                autoComplete="username"
                required
              />
            </label>
            <label>
              Password
              <input
                name="password"
                type="password"
                autoComplete="current-password"
                required
              />
            </label>
            <button disabled={busy}>Sign in</button>
          </form>
        </>
      ) : !key ? (
        <form
          onSubmit={async (e) => {
            e.preventDefault();
            wait(true);
            fail("");
            const pass = String(new FormData(e.currentTarget).get("pass"));
            e.currentTarget.reset();
            try {
              const candidate = await derive(pass, device);
              const [row] = await api(
                "dashboard_reports?device_id=eq." + device,
              );
              if (row) openBox(candidate, "report", row.box);
              unlock(candidate);
            } catch {
              fail("Unable to unlock report");
            } finally {
              wait(false);
            }
          }}
        >
          <label>
            Device
            <select
              required
              value={device}
              onChange={(e) => select(e.target.value)}
              disabled={busy}
            >
              <option value="">Choose a device</option>
              {session.devices.map((d) => (
                <option key={d.device_id} value={d.device_id}>
                  {d.name} · {d.device_id}
                </option>
              ))}
            </select>
          </label>
          <label>
            Dashboard passphrase
            <input required name="pass" type="password" autoComplete="off" />
          </label>
          <button disabled={busy}>Unlock</button>
        </form>
      ) : (
        <Room api={api} device={device} secret={key} token={session.token} />
      )}
      <output>{error}</output>
    </>
  );
}

function Room({
  api,
  device,
  secret,
  token,
}: {
  api: Api;
  device: string;
  secret: Uint8Array;
  token: string;
}) {
  const [page, go] = useState("Status");
  const [report, setReport] = useState<Report>({});
  const [stamp, date] = useState("");
  const [heartbeat, beat] = useState("");
  const [snapshots, backup] = useState<Snapshot[]>([]);
  const [history, list] = useState<
    { id: string; kind: string; text: string; result?: string }[]
  >([]);
  const [offline, warn] = useState(false);
  const [query, search] = useState("");
  const [notice, tell] = useState("");
  const [busy, wait] = useState(false);
  const [refresh, tick] = useState(0);
  useEffect(() => {
    let stopped = false,
      timer: ReturnType<typeof setTimeout>;
    const filter = "?device_id=eq." + device;
    async function poll() {
      try {
        const [[row], beats, rows, mail] = await Promise.all([
          api("dashboard_reports" + filter),
          api("heartbeats" + filter),
          api(
            "snapshots" +
              filter +
              "&select=revision,ts,full_snapshot&order=revision.desc&limit=30",
          ),
          api(
            "dashboard_mail" +
              filter +
              "&select=id,kind,box,dashboard_results(box)&order=created_at.desc&limit=30",
          ),
        ]);
        if (stopped) return;
        beat(beats[0]?.ts);
        backup(rows);
        if (!row) {
          warn(false);
          return;
        }
        const data = JSON.parse(openBox(secret, "report", row.box));
        if (
          !data ||
          !Object.values(data).every(
            (v) =>
              Array.isArray(v) &&
              v.length <= 500 &&
              v.every((s) => typeof s === "string"),
          )
        )
          throw Error();
        setReport(data);
        date(row.updated_at);
        list(
          mail.map((m: Mail) => ({
            id: m.id,
            kind: m.kind,
            text: openBox(secret, m.kind + "/" + m.id, m.box),
            result: m.dashboard_results
              ? openBox(secret, "result/" + m.id, m.dashboard_results.box)
              : undefined,
          })),
        );
        warn(false);
      } catch {
        if (!stopped) warn(true);
      }
      if (!stopped) timer = setTimeout(poll, 4000);
    }
    poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [refresh, device, secret, api]);
  async function send(kind: string, payload: unknown) {
    if (!stamp) return false;
    wait(true);
    tell("");
    try {
      const id = crypto.randomUUID();
      await api("dashboard_mail", {
        device_id: device,
        id,
        kind,
        box: seal(secret, kind + "/" + id, JSON.stringify(payload)),
      });
      tick((n) => n + 1);
      tell("Queued for device");
      return true;
    } catch {
      tell("Submission unconfirmed. Check recent requests before retrying.");
      return false;
    } finally {
      wait(false);
    }
  }
  return (
    <>
      <nav aria-label="Workspace">
        {pages.map((p) => (
          <button
            key={p}
            aria-pressed={p === page}
            onClick={() => {
              go(p);
              tell("");
              search("");
            }}
          >
            {p}
          </button>
        ))}
      </nav>
      <h1>{page}</h1>
      {!stamp && (
        <p>Waiting for an encrypted device report. Requests are disabled.</p>
      )}
      {offline && <output>Refresh failed. Displayed data may be stale.</output>}
      {page === "Status" && (
        <section>
          Last heartbeat　{heartbeat || "Unknown"}
          <p>Report　{stamp || "Waiting"}</p>
        </section>
      )}
      {page === "Tasks" && <Tasks token={token} />}
      {page === "Vault" && <Vault device={device} />}
      {page === "Backups" && (
        <>
          <p>
            On a trusted host, configure the recovery environment and a fresh
            database path. Run{" "}
            <code>JARVIS_DB=fresh.db jarvis restore --from supabase</code>.
            Verify before switching databases.
          </p>
          {snapshots.length === 0 && "No snapshots listed"}
          {snapshots.map((s) => (
            <article key={s.revision}>
              #{s.revision} · {s.full_snapshot ? "Full" : "Incremental"} ·{" "}
              {s.ts}
            </article>
          ))}
        </>
      )}
      {page === "Chat" && (
        <form
          onSubmit={async (e) => {
            e.preventDefault();
            const form = e.currentTarget;
            if (await send("ask", new FormData(form).get("question")))
              form.reset();
          }}
        >
          <label>
            Question
            <textarea required name="question" maxLength={2000} />
          </label>
          <p>Keep vault values and credentials out of requests.</p>
          <button disabled={busy || !stamp}>Send</button>
        </form>
      )}
      {page === "Memory" && (
        <label>
          Search memory
          <input
            type="search"
            value={query}
            onChange={(e) => search(e.target.value)}
          />
        </label>
      )}
      {groups[page]?.map((group) => {
        const entries = report[group] ?? [];
        return (
          <section key={group}>
            <h2>{group}</h2>
            {!entries.length && "No reported entries"}
            {entries.map((text, index) => {
              if (!text.toLowerCase().includes(query.toLowerCase()))
                return null;
              return page === "Memory" || page === "Settings" ? (
                <form
                  key={index + text}
                  onSubmit={(e) => {
                    e.preventDefault();
                    send(
                      group === "Facts"
                        ? "fact"
                        : group === "Chunks"
                          ? "chunk"
                          : "settings",
                      {
                        group,
                        index,
                        previous: text,
                        value: new FormData(e.currentTarget).get("edit"),
                      },
                    );
                  }}
                >
                  <label>
                    {group} {index + 1}
                    <textarea
                      name="edit"
                      defaultValue={text}
                      required
                      maxLength={2000}
                    />
                  </label>
                  <button disabled={busy}>Request edit</button>
                </form>
              ) : (
                <p key={index}>{text}</p>
              );
            })}
          </section>
        );
      })}
      <output>{notice}</output>
      {["Chat", "Memory", "Settings", "Status"].includes(page) && (
        <>
          <h2>Recent requests</h2>
          {history.map((m) => (
            <article key={m.id}>
              <strong>{m.kind}</strong>
              <p>{m.text}</p>
              <span>{m.result ?? "pending"}</span>
            </article>
          ))}
        </>
      )}
    </>
  );
}

type Task = {
  id: number;
  kind: string;
  title: string;
  status: string;
  channel: string;
  result: string | null;
  next_action: string | null;
  approvals: number;
  updated_at: number;
};

// Direct mode reads the real task table from the phone gateway. The server
// route checks the Supabase session and holds the gateway token.
function Tasks({ token }: { token: string }) {
  const [items, setItems] = useState<Task[]>([]);
  const [note, tell] = useState("");
  const [busy, wait] = useState(false);
  async function load() {
    try {
      const response = await fetch("/api/tasks", {
        headers: { Authorization: "Bearer " + token },
        cache: "no-store",
        signal: AbortSignal.timeout(15000),
      });
      if (response.status === 503) {
        tell(
          "Direct mode is off. Set JARVIS_GATEWAY_URL and JARVIS_GATEWAY_TOKEN on the server.",
        );
        return;
      }
      if (!response.ok) throw Error();
      const data = await response.json();
      setItems(Array.isArray(data.items) ? data.items : []);
      tell("");
    } catch {
      tell("Gateway unreachable. Showing the last known state.");
    }
  }
  async function act(id: number, action: string) {
    wait(true);
    tell("");
    try {
      const response = await fetch("/api/tasks", {
        method: "POST",
        headers: {
          Authorization: "Bearer " + token,
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ id, action }),
        cache: "no-store",
        signal: AbortSignal.timeout(15000),
      });
      if (response.status === 409) {
        tell("Not allowed in this state.");
      } else if (!response.ok) {
        throw Error();
      } else {
        tell("Sent to the phone.");
      }
      await load();
    } catch {
      tell("Request failed.");
    } finally {
      wait(false);
    }
  }
  useEffect(() => {
    load();
    const timer = setInterval(load, 5000);
    return () => clearInterval(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [token]);
  return (
    <section>
      <p>
        Live task state from the phone. A task that waits for approval shows
        the approval count. The result is the recorded reply.
      </p>
      {!items.length && "No tasks reported"}
      {items.map((t) => (
        <article key={t.id}>
          <strong>
            #{t.id} · {t.status}
          </strong>
          <p>{t.title}</p>
          <span>
            {t.kind} · {t.channel} · approvals {t.approvals}
          </span>
          {t.next_action && <p>Next: {t.next_action}</p>}
          {t.result && <p>Result: {t.result}</p>}
          <button disabled={busy} onClick={() => act(t.id, "approve")}>
            Approve
          </button>
          <button disabled={busy} onClick={() => act(t.id, "cancel")}>
            Cancel
          </button>
          <button disabled={busy} onClick={() => act(t.id, "resume")}>
            Resume
          </button>
        </article>
      ))}
      <output>{note}</output>
    </section>
  );
}
