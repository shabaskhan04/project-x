"use client";
import { useEffect, useState } from "react";

// Gateway-owned control screens. Every value comes from the live gateway; no
// screen invents a provider, model, account or result.

async function direct(
  token: string,
  path: string,
  method: "GET" | "POST" | "PUT" | "DELETE" = "GET",
  body?: unknown,
): Promise<any> {
  const target =
    method === "GET"
      ? "/api/direct?path=" + encodeURIComponent(path)
      : "/api/direct";
  const response = await fetch(target, {
    method: method === "GET" ? "GET" : "POST",
    headers: {
      Authorization: "Bearer " + token,
      "Content-Type": "application/json",
    },
    body: method === "GET" ? undefined : JSON.stringify({ path, method, body }),
    cache: "no-store",
    signal: AbortSignal.timeout(15000),
  });
  if (response.status === 503) throw Error("direct mode is off");
  if (!response.ok) throw Error("request failed");
  return response.json();
}

function useJson(token: string, path: string, refresh = 0) {
  const [data, setData] = useState<any>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let stopped = false;
    async function load() {
      try {
        const value = await direct(token, path);
        if (!stopped) {
          setData(value);
          setError("");
        }
      } catch (e) {
        if (!stopped) setError(String(e));
      }
    }
    load();
    const timer = setInterval(load, 5000);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [token, path, refresh]);
  return { data, error };
}

export function Providers({ token }: { token: string }) {
  const [refresh, tick] = useState(0);
  const { data, error } = useJson(token, "/v1/providers", refresh);
  const [note, tell] = useState("");
  async function act(path: string, body: unknown, method: "POST" | "DELETE" = "POST") {
    try {
      await direct(token, path, method, body);
      tell("Saved.");
      tick((n) => n + 1);
    } catch {
      tell("Request failed.");
    }
  }
  return (
    <section>
      <p>
        Bring your own key. A key is stored sealed in the gateway database and
        is never returned. Enabling a provider is an explicit owner action.
      </p>
      {error && <output>{error}</output>}
      {!data?.items?.length && "No providers configured"}
      {(data?.items ?? []).map((p: any) => (
        <article key={p.name}>
          <strong>{p.name}</strong> · {p.kind} · {p.model} · {p.cost}
          <p>
            {p.endpoint} · key {p.has_key ? "stored" : "missing"} ·{" "}
            {p.enabled ? "enabled" : "disabled"}
          </p>
          <button onClick={() => act("/v1/providers/enable", { name: p.name, enabled: !p.enabled })}>
            {p.enabled ? "Disable" : "Enable"}
          </button>
          <button onClick={() => act("/v1/providers/test", { name: p.name })}>Test</button>
          <button onClick={() => act("/v1/providers", { name: p.name }, "DELETE")}>Remove</button>
        </article>
      ))}
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const f = new FormData(e.currentTarget);
          const body: any = {
            name: f.get("name"),
            kind: f.get("kind"),
            model: f.get("model"),
            enabled: true,
          };
          if (f.get("endpoint")) body.endpoint = f.get("endpoint");
          if (f.get("key")) body.api_key = f.get("key");
          await act("/v1/providers", body);
          e.currentTarget.reset();
        }}
      >
        <h2>Add provider</h2>
        <label>Name<input name="name" required maxLength={64} /></label>
        <label>
          Kind
          <select name="kind" defaultValue="groq">
            {["groq","openai","openrouter","google","anthropic","xai","cerebras","local","custom"].map((k) => (
              <option key={k}>{k}</option>
            ))}
          </select>
        </label>
        <label>Model<input name="model" required maxLength={256} /></label>
        <label>Endpoint (optional)<input name="endpoint" maxLength={1024} /></label>
        <label>API key (optional)<input name="key" type="password" autoComplete="off" maxLength={4096} /></label>
        <button>Add</button>
      </form>
      <output>{note}</output>
    </section>
  );
}

export function Routing({ token }: { token: string }) {
  const [refresh, tick] = useState(0);
  const { data, error } = useJson(token, "/v1/routing", refresh);
  const [note, tell] = useState("");
  async function save(mode: string, roles: Record<string, string>) {
    try {
      await direct(token, "/v1/routing", "POST", { mode, roles });
      tell("Routing saved.");
      tick((n) => n + 1);
    } catch {
      tell("Request failed.");
    }
  }
  return (
    <section>
      <p>
        Routing decides which backend serves each role. Manual mode never
        silently falls back. Offline-only never uses a cloud provider.
      </p>
      {error && <output>{error}</output>}
      {data && (
        <>
          <p>Mode: {data.mode}</p>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              const f = new FormData(e.currentTarget);
              const roles: Record<string, string> = {};
              for (const role of ["simple","conversation","reasoning","tools","coding"]) {
                const value = String(f.get(role) ?? "").trim();
                if (value) roles[role] = value;
              }
              save(String(f.get("mode")), roles);
            }}
          >
            <label>
              Mode
              <select name="mode" defaultValue={data.mode}>
                {(data.modes ?? []).map((m: string) => <option key={m}>{m}</option>)}
              </select>
            </label>
            {["simple","conversation","reasoning","tools","coding"].map((role) => (
              <label key={role}>
                {role} target
                <input name={role} defaultValue={data.roles?.[role] ?? ""} placeholder="provider or provider:model" maxLength={320} />
              </label>
            ))}
            <button>Save routing</button>
          </form>
          <h2>Resolved chain</h2>
          <pre>{JSON.stringify(data.resolved, null, 2)}</pre>
        </>
      )}
      <output>{note}</output>
    </section>
  );
}

export function Models({ token }: { token: string }) {
  const [refresh, tick] = useState(0);
  const { data, error } = useJson(token, "/v1/models", refresh);
  const [note, tell] = useState("");
  async function act(path: string, body: unknown, method: "POST" | "DELETE" = "POST") {
    try {
      await direct(token, path, method, body);
      tell("Saved.");
      tick((n) => n + 1);
    } catch {
      tell("Request failed.");
    }
  }
  return (
    <section>
      <p>
        One local model process at a time. The file checksum is verified before
        it is registered. A missing model leaves the offline rules active.
      </p>
      {error && <output>{error}</output>}
      {!data?.items?.length && "No local models registered"}
      {(data?.items ?? []).map((m: any) => (
        <article key={m.name}>
          <strong>{m.name}</strong> · {m.enabled ? "enabled" : "disabled"}
          <p>{m.path}</p>
          <p>context {m.context} · threads {m.threads} · required {m.required_mb} MB</p>
          <button onClick={() => act("/v1/models/enable", { name: m.name, enabled: !m.enabled })}>
            {m.enabled ? "Disable" : "Enable"}
          </button>
          <button onClick={() => act("/v1/models/test", { name: m.name })}>Test</button>
          <button onClick={() => act("/v1/models", { name: m.name }, "DELETE")}>Remove</button>
        </article>
      ))}
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const f = new FormData(e.currentTarget);
          const body: any = { name: f.get("name"), path: f.get("path") };
          for (const key of ["context","threads","required_mb"]) {
            const value = String(f.get(key) ?? "").trim();
            if (value) body[key] = Number(value);
          }
          if (f.get("command")) body.command = f.get("command");
          await act("/v1/models", body);
          e.currentTarget.reset();
        }}
      >
        <h2>Add local model</h2>
        <label>Name<input name="name" required maxLength={64} /></label>
        <label>GGUF path<input name="path" required maxLength={512} /></label>
        <label>Context<input name="context" type="number" min={256} max={32768} defaultValue={2048} /></label>
        <label>Threads<input name="threads" type="number" min={1} max={8} defaultValue={2} /></label>
        <label>Required MB<input name="required_mb" type="number" min={0} max={4096} defaultValue={0} /></label>
        <label>llama command (optional)<input name="command" maxLength={512} /></label>
        <button>Add</button>
      </form>
      <output>{note}</output>
    </section>
  );
}

export function Embeddings({ token }: { token: string }) {
  const [refresh, tick] = useState(0);
  const config = useJson(token, "/v1/embedding", refresh);
  const indexes = useJson(token, "/v1/indexing", refresh);
  const [note, tell] = useState("");
  async function act(path: string, method: "POST" | "PUT", body: unknown) {
    try {
      await direct(token, path, method, body);
      tell("Saved.");
      tick((n) => n + 1);
    } catch {
      tell("Request failed.");
    }
  }
  return (
    <section>
      <p>
        Embeddings are optional. Each index is versioned by provider, model and
        revision. A chat-model change never forces a reindex.
      </p>
      {config.error && <output>{config.error}</output>}
      {config.data && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            const f = new FormData(e.currentTarget);
            const body: any = {
              provider: f.get("provider"),
              model: f.get("model"),
              enabled: f.get("enabled") === "on",
            };
            if (f.get("endpoint")) body.endpoint = f.get("endpoint");
            if (f.get("dimensions")) body.dimensions = Number(f.get("dimensions"));
            if (f.get("key")) body.api_key = f.get("key");
            act("/v1/embedding", "PUT", body);
          }}
        >
          <h2>Embedding backend</h2>
          <p>Current: {config.data.provider} / {config.data.model || "none"} · {config.data.enabled ? "enabled" : "disabled"}</p>
          <label>
            Provider
            <select name="provider" defaultValue={config.data.provider}>
              {["disabled","local","openai","custom"].map((p) => <option key={p}>{p}</option>)}
            </select>
          </label>
          <label>Model<input name="model" defaultValue={config.data.model} maxLength={256} /></label>
          <label>Endpoint<input name="endpoint" defaultValue={config.data.endpoint} maxLength={1024} /></label>
          <label>Dimensions<input name="dimensions" type="number" min={0} max={4096} defaultValue={config.data.dimensions} /></label>
          <label>API key<input name="key" type="password" autoComplete="off" maxLength={4096} /></label>
          <label><input name="enabled" type="checkbox" defaultChecked={config.data.enabled} /> Enabled</label>
          <button>Save backend</button>
        </form>
      )}
      <h2>Indexes</h2>
      {indexes.error && <output>{indexes.error}</output>}
      {!indexes.data?.items?.length && "No embedding indexes"}
      {(indexes.data?.items ?? []).map((i: any) => (
        <article key={i.id}>
          <strong>#{i.id} {i.provider}:{i.model}@{i.revision}</strong> · {i.status} · {i.indexed}/{i.total}
          {i.active && " · active"}
          <p>{i.dimensions} dimensions · {i.quant} · {i.last_error ?? "no error"}</p>
          <button onClick={() => act("/v1/indexing", "POST", { action: "activate", id: i.id })}>Activate</button>
          <button onClick={() => act("/v1/indexing", "POST", { action: "step", id: i.id })}>Index now</button>
          <button onClick={() => act("/v1/indexing", "POST", { action: "rebuild", id: i.id })}>Rebuild</button>
          <button onClick={() => act("/v1/indexing", "POST", { action: "delete", id: i.id })}>Delete</button>
        </article>
      ))}
      <p>Storage: {indexes.data?.storage?.vectors ?? 0} vectors · {indexes.data?.storage?.bytes ?? 0} bytes</p>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          const f = new FormData(e.currentTarget);
          act("/v1/indexing", "POST", {
            action: "create",
            provider: f.get("provider"),
            model: f.get("model"),
            revision: f.get("revision") || "1",
            dimensions: Number(f.get("dimensions") || 0),
          });
          e.currentTarget.reset();
        }}
      >
        <h2>Create index</h2>
        <label>Provider<input name="provider" required maxLength={64} /></label>
        <label>Model<input name="model" required maxLength={256} /></label>
        <label>Revision<input name="revision" defaultValue="1" maxLength={64} /></label>
        <label>Dimensions<input name="dimensions" type="number" min={0} max={4096} defaultValue={0} /></label>
        <button>Create</button>
      </form>
      <output>{note}</output>
    </section>
  );
}

export function Google({ token }: { token: string }) {
  const [refresh, tick] = useState(0);
  const { data, error } = useJson(token, "/v1/google/accounts", refresh);
  const [note, tell] = useState("");
  const [authUrl, setAuthUrl] = useState("");
  async function act(path: string, body: unknown) {
    try {
      const result = await direct(token, path, "POST", body);
      if (result?.url) setAuthUrl(result.url);
      tell("Saved.");
      tick((n) => n + 1);
      return result;
    } catch {
      tell("Request failed.");
    }
  }
  return (
    <section>
      <p>
        Shared Google OAuth with minimum scopes. Tokens are sealed and never
        returned. Writes create an approval task and are read back.
      </p>
      {error && <output>{error}</output>}
      {!data?.items?.length && "No Google accounts connected"}
      {(data?.items ?? []).map((a: any) => (
        <article key={a.id}>
          <strong>#{a.id} {a.email}</strong> · {a.revoked ? "revoked" : "connected"}
          <p>{a.scopes}</p>
          <button onClick={() => act("/v1/google/disconnect", { id: a.id })}>Disconnect</button>
        </article>
      ))}
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const f = new FormData(e.currentTarget);
          await act("/v1/google/authorize", {
            client_id: f.get("client_id"),
            redirect_uri: f.get("redirect_uri"),
            scopes: f.get("scopes"),
          });
        }}
      >
        <h2>Connect account</h2>
        <label>Client ID<input name="client_id" required maxLength={256} /></label>
        <label>Redirect URI<input name="redirect_uri" required defaultValue="http://127.0.0.1:8766/callback" maxLength={512} /></label>
        <label>Scopes<input name="scopes" required defaultValue="openid email https://www.googleapis.com/auth/calendar" maxLength={1024} /></label>
        <button>Create consent URL</button>
      </form>
      {authUrl && (
        <p>
          Open this URL, then paste the returned code:{" "}
          <a href={authUrl} target="_blank" rel="noreferrer">Google consent</a>
        </p>
      )}
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const f = new FormData(e.currentTarget);
          const body: any = {
            code: f.get("code"),
            state: f.get("state"),
            client_id: f.get("client_id"),
          };
          if (f.get("client_secret")) body.client_secret = f.get("client_secret");
          await act("/v1/google/complete", body);
          e.currentTarget.reset();
        }}
      >
        <h2>Complete connection</h2>
        <label>Code<input name="code" required maxLength={4096} /></label>
        <label>State<input name="state" required maxLength={32} /></label>
        <label>Client ID<input name="client_id" required maxLength={256} /></label>
        <label>Client secret (optional)<input name="client_secret" type="password" autoComplete="off" maxLength={4096} /></label>
        <button>Complete</button>
      </form>
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const f = new FormData(e.currentTarget);
          let args: unknown = {};
          try {
            args = JSON.parse(String(f.get("args") || "{}"));
          } catch {
            tell("Arguments must be JSON.");
            return;
          }
          await act("/v1/google/call", {
            action: f.get("action"),
            account_id: Number(f.get("account_id")),
            title: f.get("title") || f.get("action"),
            args,
          });
          e.currentTarget.reset();
        }}
      >
        <h2>Run a Google action</h2>
        <p>A write creates a waiting approval task. A read runs now.</p>
        <label>Action<input name="action" required defaultValue="calendar.list" maxLength={64} /></label>
        <label>Account ID<input name="account_id" type="number" min={1} required /></label>
        <label>Title for a write<input name="title" maxLength={512} /></label>
        <label>Arguments JSON<textarea name="args" defaultValue="{}" maxLength={16000} /></label>
        <button>Run</button>
      </form>
      <output>{note}</output>
    </section>
  );
}

export function Reminders({ token }: { token: string }) {
  const [refresh, tick] = useState(0);
  const { data, error } = useJson(token, "/v1/reminders", refresh);
  const [note, tell] = useState("");
  async function act(method: "POST" | "DELETE", body: unknown) {
    try {
      await direct(token, "/v1/reminders", method, body);
      tell("Saved.");
      tick((n) => n + 1);
    } catch {
      tell("Request failed.");
    }
  }
  return (
    <section>
      <p>Reminders are local and durable. They survive a restart and an offline period.</p>
      {error && <output>{error}</output>}
      <pre>{JSON.stringify(data?.items ?? data ?? [], null, 2)}</pre>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          const f = new FormData(e.currentTarget);
          act("POST", { when: f.get("when"), text: f.get("text") });
          e.currentTarget.reset();
        }}
      >
        <label>When<input name="when" required placeholder="tomorrow 09:00" maxLength={128} /></label>
        <label>Text<input name="text" required maxLength={512} /></label>
        <button>Add reminder</button>
      </form>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          const f = new FormData(e.currentTarget);
          act("DELETE", { id: Number(f.get("id")) });
          e.currentTarget.reset();
        }}
      >
        <label>Reminder ID<input name="id" type="number" min={1} required /></label>
        <button>Cancel reminder</button>
      </form>
      <output>{note}</output>
    </section>
  );
}

export function Backup({ token }: { token: string }) {
  const [refresh, tick] = useState(0);
  const { data, error } = useJson(token, "/v1/backup/status", refresh);
  const [note, tell] = useState("");
  async function act(path: string, body: unknown) {
    try {
      await direct(token, path, "POST", body);
      tell("Request accepted.");
      tick((n) => n + 1);
    } catch {
      tell("Request failed.");
    }
  }
  return (
    <section>
      <p>
        Encrypted backup is automatic when Supabase is configured. A restore
        must target a fresh database and is verified before use.
      </p>
      {error && <output>{error}</output>}
      {data && (
        <>
          <p>Configured: {data.configured ? "yes" : "no"}</p>
          <p>Last attempt: {data.last_attempt || "never"} · Last success: {data.last_success || "never"}</p>
          <p>Health: {data.ok ? "ok" : "not ok"} · Pending operations: {data.pending_ops}</p>
          {data.error && <p>Last error: {data.error}</p>}
        </>
      )}
      <button onClick={() => act("/v1/admin/sync", {})}>Sync now</button>
      <button onClick={() => act("/v1/admin/backup", {})}>Local snapshot</button>
      <output>{note}</output>
    </section>
  );
}

export function SettingsPanel({ token }: { token: string }) {
  const { data, error } = useJson(token, "/v1/settings");
  return (
    <section>
      <p>
        These values come from the live gateway. A missing service is shown as
        unavailable, never as a fake success.
      </p>
      {error && <output>{error}</output>}
      {data && (
        <>
          <p>Telegram: {data.telegram ? "configured" : "not configured"}</p>
          <p>Voice engine: {data.voice ? "configured" : "not configured"}</p>
          <p>Cloud: {data.cloud ? "enabled" : "disabled"}</p>
          <p>Supabase sync: {data.sync ? "configured" : "not configured"}</p>
          <p>LAN: {data.lan ? "enabled" : "disabled"}</p>
          <p>Worker repositories: {data.worker_repos ? "configured" : "not configured"}</p>
          <p>Providers: {data.providers} · Local models: {data.local_models} · Google accounts: {data.google_accounts}</p>
          <p>Active index: {data.active_index ? `${data.active_index.model} (${data.active_index.status})` : "none"}</p>
          <h2>Privacy</h2>
          <p>Vault values to cloud: {data.privacy?.vault_cloud ? "yes" : "never"}</p>
          <p>Private phone audio local by default: {data.privacy?.local_audio_default ? "yes" : "no"}</p>
          <p>Credentials returned by APIs: {data.privacy?.credentials_returned ? "yes" : "never"}</p>
        </>
      )}
    </section>
  );
}
