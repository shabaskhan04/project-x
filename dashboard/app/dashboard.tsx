"use client";
import { useEffect, useState } from "react";
import { derive, seal, openBox } from "./crypto";
import Vault from "./vault";
import {
  Backup,
  Embeddings,
  Google,
  Models,
  Providers,
  Reminders,
  Routing,
  SettingsPanel,
} from "./control";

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
  "Overview",
  "Chat",
  "Tasks",
  "Approvals",
  "Progress",
  "Memory",
  "Decisions",
  "Reminders",
  "Providers",
  "Routing",
  "Local models",
  "Embeddings",
  "Google",
  "MCP",
  "Telegram",
  "Voice",
  "Workers",
  "Patches",
  "Backup",
  "Device",
  "Privacy",
  "Vault",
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
                // Direct mode does not need an encrypted device report. When
                // no report-producing device is paired, open the live gateway
                // views immediately instead of blocking on a relay.
                if (!devices.length) {
                  select("direct");
                  unlock(new Uint8Array(32));
                }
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
  const [page, go] = useState("Overview");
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
      {page === "Overview" && (
        <section>
          <h2>Live gateway</h2>
          <Direct token={token} path="/v1/status" />
          <h2>Device report</h2>
          <p>
            Last heartbeat　{heartbeat || "Unknown"} · Report　
            {stamp || "Waiting"}
          </p>
          {["Health", "Queues", "Errors"].map((group) => (
            <p key={group}>
              {group}: {(report[group] ?? []).length} entries
            </p>
          ))}
          <p>
            Direct mode reads live gateway data. Without a gateway URL, requests
            use the encrypted relay to the phone.
          </p>
        </section>
      )}
      {page === "Status" && (
        <section>
          Last heartbeat　{heartbeat || "Unknown"}
          <p>Report　{stamp || "Waiting"}</p>
        </section>
      )}
      {page === "Tasks" && <Tasks token={token} />}
      {page === "Approvals" && <Tasks token={token} status="waiting_approval" />}
      {page === "Progress" && <Tasks token={token} finished />}
      {page === "Workers" && <Workers token={token} />}
      {page === "Patches" && <Workers token={token} patchesOnly />}
      {page === "MCP" && <Direct token={token} path="/v1/integrations" />}
      {page === "Providers" && <Providers token={token} />}
      {page === "Routing" && <Routing token={token} />}
      {page === "Local models" && <Models token={token} />}
      {page === "Embeddings" && <Embeddings token={token} />}
      {page === "Google" && <Google token={token} />}
      {page === "Reminders" && <Reminders token={token} />}
      {page === "Decisions" && (
        <>
          <Direct token={token} path="/v1/decisions" />
          <Direct token={token} path="/v1/conflicts" />
        </>
      )}
      {page === "Backup" && <Backup token={token} />}
      {page === "Device" && (
        <>
          <Direct token={token} path="/v1/status" />
          <Direct token={token} path="/v1/nodes" />
        </>
      )}
      {page === "Telegram" && <SettingsPanel token={token} />}
      {page === "Voice" && <SettingsPanel token={token} />}
      {page === "Privacy" && <SettingsPanel token={token} />}
      {page === "Vault" && <Vault device={device} />}

      {page === "Chat" && (
        <Chat token={token} relay={send} canRelay={!!stamp} />
      )}
      {page === "Memory" && (
        <>
          <MemoryTools token={token} />
          <Direct token={token} path="/v1/decisions" />
          <Direct token={token} path="/v1/conflicts" />
          <label>
            Search memory
            <input
              type="search"
              value={query}
              onChange={(e) => search(e.target.value)}
            />
          </label>
        </>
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
  priority?: number;
  retries?: number;
  checkpoint?: string | null;
};

// Direct mode reads the real task table from the phone gateway. The server
// route checks the Supabase session and holds the gateway token.
function Tasks({
  token,
  status,
  kind,
  finished,
}: {
  token: string;
  status?: string;
  kind?: string;
  finished?: boolean;
}) {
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
      {items
        .filter(
          (t) =>
            (!status || t.status === status) &&
            (!kind || t.kind === kind) &&
            (!finished || ["done", "failed", "cancelled", "unknown"].includes(t.status)),
        )
        .map((t) => (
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

type Worker = {
  id: number;
  name: string;
  status: string;
  last_seen: number;
  lease_task: number | null;
};
type Patch = {
  id: number;
  task_id: number;
  status: string;
  patch: string;
  created_at: number;
};

// Direct mode reads workers and proposed patches from the phone gateway.
function Workers({ token, patchesOnly }: { token: string; patchesOnly?: boolean }) {
  const [workers, setWorkers] = useState<Worker[]>([]);
  const [patches, setPatches] = useState<Patch[]>([]);
  const [note, tell] = useState("");
  const [busy, wait] = useState(false);
  async function load() {
    try {
      const [w, p] = await Promise.all([
        fetch("/api/direct?path=/v1/workers", {
          headers: { Authorization: "Bearer " + token },
          cache: "no-store",
          signal: AbortSignal.timeout(15000),
        }),
        fetch("/api/direct?path=/v1/patches", {
          headers: { Authorization: "Bearer " + token },
          cache: "no-store",
          signal: AbortSignal.timeout(15000),
        }),
      ]);
      if (w.status === 503 || p.status === 503) {
        tell(
          "Direct mode is off. Set JARVIS_GATEWAY_URL and JARVIS_GATEWAY_TOKEN on the server.",
        );
        return;
      }
      if (!w.ok || !p.ok) throw Error();
      const wd = await w.json();
      const pd = await p.json();
      setWorkers(Array.isArray(wd.items) ? wd.items : []);
      setPatches(Array.isArray(pd.items) ? pd.items : []);
      tell("");
    } catch {
      tell("Gateway unreachable. Showing the last known state.");
    }
  }
  async function decide(id: number, action: string) {
    wait(true);
    tell("");
    try {
      const response = await fetch("/api/direct", {
        method: "POST",
        headers: {
          Authorization: "Bearer " + token,
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ id, action }),
        cache: "no-store",
        signal: AbortSignal.timeout(15000),
      });
      if (!response.ok) throw Error();
      tell("Decision recorded. Nothing is pushed or deployed.");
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
      {!patchesOnly && <h2>Workers</h2>}
      {!patchesOnly && !workers.length && "No workers registered"}
      {!patchesOnly && workers.map((w) => (
        <article key={w.id}>
          <strong>{w.name}</strong> · {w.status}
          <p>
            Last seen {w.last_seen}
            {w.lease_task != null && ` · task #${w.lease_task}`}
          </p>
        </article>
      ))}
      <h2>Proposed patches</h2>
      {!patches.length && "No proposed patches"}
      {patches.map((p) => (
        <article key={p.id}>
          <strong>
            Patch #{p.id} · task #{p.task_id} · {p.status}
          </strong>
          <pre>{p.patch.slice(0, 2000)}</pre>
          {p.status === "pending" && (
            <>
              <button disabled={busy} onClick={() => decide(p.id, "approve")}>
                Approve
              </button>
              <button disabled={busy} onClick={() => decide(p.id, "reject")}>
                Reject
              </button>
            </>
          )}
        </article>
      ))}
      <output>{note}</output>
    </section>
  );
}

// Direct mode read-only view for a single allowlisted gateway path.
function Direct({ token, path }: { token: string; path: string }) {
  const [data, setData] = useState<unknown>(null);
  const [note, tell] = useState("");
  useEffect(() => {
    let stopped = false;
    async function load() {
      try {
        const response = await fetch("/api/direct?path=" + path, {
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
        if (!stopped) setData(await response.json());
        if (!stopped) tell("");
      } catch {
        if (!stopped) tell("Gateway unreachable.");
      }
    }
    load();
    const timer = setInterval(load, 5000);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [path, token]);
  return (
    <section>
      <pre>{data ? JSON.stringify(data, null, 2) : "Waiting for data"}</pre>
      <output>{note}</output>
    </section>
  );
}

// Chat uses the live gateway in direct mode and the encrypted relay otherwise.
function Chat({
  token,
  relay,
  canRelay,
}: {
  token: string;
  relay: (kind: string, payload: unknown) => Promise<boolean>;
  canRelay: boolean;
}) {
  const [direct, setDirect] = useState<boolean | null>(null);
  const [items, setItems] = useState<Task[]>([]);
  const [note, tell] = useState("");
  const [busy, wait] = useState(false);
  async function load() {
    try {
      const response = await fetch("/api/direct?path=/v1/tasks", {
        headers: { Authorization: "Bearer " + token },
        cache: "no-store",
        signal: AbortSignal.timeout(15000),
      });
      if (response.status === 503) {
        setDirect(false);
        return;
      }
      if (!response.ok) throw Error();
      const data = await response.json();
      setItems(
        (Array.isArray(data.items) ? data.items : []).filter(
          (t: Task) => t.kind === "chat",
        ),
      );
      setDirect(true);
    } catch {
      setDirect((known) => known ?? false);
    }
  }
  async function ask(text: string): Promise<boolean> {
    tell("");
    wait(true);
    try {
      if (!direct) return await relay("ask", text);
      const response = await fetch("/api/direct", {
        method: "POST",
        headers: {
          Authorization: "Bearer " + token,
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ path: "/v1/chat", text }),
        cache: "no-store",
        signal: AbortSignal.timeout(15000),
      });
      if (!response.ok) throw Error();
      const data = await response.json();
      tell(String(data.reply ?? "No reply"));
      await load();
      return true;
    } catch {
      tell("Request failed.");
      return false;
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
        {direct === true
          ? "Direct mode: this page reads and writes the live gateway."
          : direct === false
            ? "Relay mode: messages are encrypted and queued for the phone."
            : "Checking gateway..."}
      </p>
      {direct === true && (
        <>
          <h2>Shared chat history</h2>
          {!items.length && "No chat messages yet"}
          {items.slice(0, 20).map((t) => (
            <article key={t.id}>
              <strong>
                #{t.id} · {t.status}
              </strong>
              <p>{t.title}</p>
              {t.result && <span>{t.result}</span>}
            </article>
          ))}
        </>
      )}
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const form = e.currentTarget;
          const text = String(new FormData(form).get("question") ?? "");
          if (text.trim() && (await ask(text))) form.reset();
        }}
      >
        <label>
          Question
          <textarea required name="question" maxLength={1000} />
        </label>
        <p>Keep vault values and credentials out of requests.</p>
        <button disabled={busy || (!direct && !canRelay)}>Send</button>
      </form>
      <output>{note}</output>
    </section>
  );
}

// Memory corrections, provenance lookup and fact deletion use direct mode.
function MemoryTools({ token }: { token: string }) {
  const [note, tell] = useState("");
  const [busy, wait] = useState(false);
  async function post(body: unknown, chat: boolean, ok: string) {
    wait(true);
    tell("");
    try {
      const response = await fetch("/api/direct", {
        method: "POST",
        headers: {
          Authorization: "Bearer " + token,
          "Content-Type": "application/json",
        },
        body: JSON.stringify(body),
        cache: "no-store",
        signal: AbortSignal.timeout(15000),
      });
      if (response.status === 503) {
        tell("Direct mode is off. Use the encrypted edit request below.");
        return;
      }
      if (!response.ok) throw Error();
      const data = await response.json();
      tell(chat ? String(data.reply ?? ok) : ok);
    } catch {
      tell("Request failed.");
    } finally {
      wait(false);
    }
  }
  return (
    <section>
      <h2>Corrections, provenance and deletion</h2>
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const form = e.currentTarget;
          const data = new FormData(form);
          const key = String(data.get("key") ?? "").trim();
          const value = String(data.get("value") ?? "").trim();
          if (!key || !value) return;
          await post({ path: "/v1/chat", text: `correct my ${key} to ${value}` }, true, "Correction sent.");
          form.reset();
        }}
      >
        <label>
          Fact key
          <input required name="key" maxLength={64} />
        </label>
        <label>
          New value
          <input required name="value" maxLength={80} />
        </label>
        <button disabled={busy}>Correct fact</button>
      </form>
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const form = e.currentTarget;
          const key = String(new FormData(form).get("key") ?? "").trim();
          if (!key) return;
          await post({ path: "/v1/chat", text: `where did you learn my ${key}?` }, true, "Source lookup sent.");
          form.reset();
        }}
      >
        <label>
          Fact key for source lookup
          <input required name="key" maxLength={64} />
        </label>
        <button disabled={busy}>Show source</button>
      </form>
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const form = e.currentTarget;
          const key = String(new FormData(form).get("key") ?? "").trim();
          if (!key || !window.confirm("Delete the live fact for this key?")) return;
          await post({ path: "/v1/facts/delete", key }, false, "Fact deleted.");
          form.reset();
        }}
      >
        <label>
          Fact key to delete
          <input required name="key" maxLength={64} />
        </label>
        <button disabled={busy}>Delete fact</button>
      </form>
      <output>{note}</output>
    </section>
  );
}
