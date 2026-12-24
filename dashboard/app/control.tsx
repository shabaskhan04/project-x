"use client";

import { useEffect, useState } from "react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";

// Gateway-owned control screens. Every value comes from the live gateway; no
// screen invents a provider, model, account or result. The dashboard may run
// on Vercel, so /api/direct calls the phone gateway through its tunnel URL.

export async function direct(
  token: string,
  path: string,
  method: "GET" | "POST" | "PUT" | "DELETE" = "GET",
  body?: unknown,
): Promise<any> {
  const target =
    method === "GET" ? "/api/direct?path=" + encodeURIComponent(path) : "/api/direct";
  const response = await fetch(target, {
    method: method === "GET" ? "GET" : "POST",
    headers: {
      Authorization: "Bearer " + token,
      "Content-Type": "application/json",
    },
    body: method === "GET" ? undefined : JSON.stringify({ path, method, body }),
    cache: "no-store",
    signal: AbortSignal.timeout(25000),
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

function Note({ text }: { text: string }) {
  if (!text) return null;
  return (
    <output className="block rounded-xl border border-amber-400/25 bg-amber-400/10 px-4 py-2 text-sm text-amber-200">
      {text}
    </output>
  );
}

function ErrorNote({ text }: { text: string }) {
  if (!text) return null;
  return (
    <output className="block rounded-xl border border-destructive/30 bg-destructive/10 px-4 py-2 text-sm text-red-200">
      {text}
    </output>
  );
}

const inputClass = "h-10 rounded-xl bg-background/60";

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
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        Cloud-first: providers answer open questions, planning and agents.
        Bring your own key. A key is stored sealed in the gateway database and
        is never returned. An API key does not prove a free account: choose
        cost &ldquo;free&rdquo; only after you verify zero-cost entitlement.
      </p>
      <ErrorNote text={error} />
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="flex flex-row items-center justify-between gap-3 px-5">
          <div>
            <CardTitle className="text-base font-medium">Providers</CardTitle>
            <CardDescription>Cloud and local model backends.</CardDescription>
          </div>
          <Badge variant="secondary">{(data?.items ?? []).length}</Badge>
        </CardHeader>
        <CardContent className="space-y-3 px-5">
          {!data?.items?.length && (
            <p className="text-sm text-muted-foreground">
              No providers configured
            </p>
          )}
          {(data?.items ?? []).map((p: any) => (
            <article
              key={p.name}
              className="rounded-2xl border border-border/60 bg-background/40 p-4"
            >
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <strong className="text-sm font-medium">{p.name}</strong>
                    <Badge variant="outline">{p.kind}</Badge>
                    <span className="text-xs text-muted-foreground">
                      {p.model} · {p.cost}
                    </span>
                  </div>
                  <p className="mt-1 break-all text-xs text-muted-foreground">
                    {p.endpoint} · key {p.has_key ? "stored" : "missing"} ·{" "}
                    {p.enabled ? "enabled" : "disabled"}
                  </p>
                </div>
                <div className="flex flex-wrap gap-2">
                  <Button
                    size="sm"
                    variant={p.enabled ? "outline" : "default"}
                    className="rounded-full"
                    onClick={() =>
                      act("/v1/providers/enable", {
                        name: p.name,
                        enabled: !p.enabled,
                      })
                    }
                  >
                    {p.enabled ? "Disable" : "Enable"}
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    className="rounded-full"
                    onClick={() => act("/v1/providers/test", { name: p.name })}
                  >
                    Test
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    className="rounded-full"
                    onClick={() =>
                      act("/v1/providers", { name: p.name }, "DELETE")
                    }
                  >
                    Remove
                  </Button>
                </div>
              </div>
            </article>
          ))}
        </CardContent>
      </Card>
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">Add provider</CardTitle>
        </CardHeader>
        <CardContent className="px-5">
          <form
            className="grid gap-4 sm:grid-cols-2"
            onSubmit={async (e) => {
              e.preventDefault();
              const form = e.currentTarget;
              const f = new FormData(form);
              const body: any = {
                name: f.get("name"),
                kind: f.get("kind"),
                model: f.get("model"),
                cost: f.get("cost"),
                enabled: true,
              };
              if (f.get("endpoint")) body.endpoint = f.get("endpoint");
              if (f.get("key")) body.api_key = f.get("key");
              await act("/v1/providers", body);
              form.reset();
            }}
          >
            <div className="space-y-2">
              <Label htmlFor="provider-name">Name</Label>
              <Input
                id="provider-name"
                name="name"
                required
                maxLength={64}
                className={inputClass}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="provider-kind">Kind</Label>
              <select
                id="provider-kind"
                name="kind"
                defaultValue="groq"
                className="h-10 w-full rounded-xl border border-input bg-background/60 px-3 text-sm outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50"
              >
                {[
                  "groq",
                  "gemini",
                  "openai",
                  "openrouter",
                  "google",
                  "anthropic",
                  "xai",
                  "cerebras",
                  "local",
                  "custom",
                ].map((k) => (
                  <option key={k}>{k}</option>
                ))}
              </select>
            </div>
            <div className="space-y-2">
              <Label htmlFor="provider-model">Model</Label>
              <Input
                id="provider-model"
                name="model"
                required
                maxLength={256}
                className={inputClass}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="provider-endpoint">Endpoint (optional)</Label>
              <Input
                id="provider-endpoint"
                name="endpoint"
                maxLength={1024}
                className={inputClass}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="provider-cost">Cost class (verify before free-only)</Label>
              <select
                id="provider-cost"
                name="cost"
                defaultValue="unknown"
                className="h-10 w-full rounded-xl border border-input bg-background/60 px-3 text-sm outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50"
              >
                {["unknown", "free", "paid", "local"].map((c) => (
                  <option key={c}>{c}</option>
                ))}
              </select>
            </div>
            <div className="space-y-2 sm:col-span-2">
              <Label htmlFor="provider-key">API key (optional)</Label>
              <Input
                id="provider-key"
                name="key"
                type="password"
                autoComplete="off"
                maxLength={4096}
                className={inputClass}
              />
            </div>
            <div className="sm:col-span-2">
              <Button type="submit" className="rounded-full px-5">
                Add
              </Button>
            </div>
          </form>
        </CardContent>
      </Card>
      <Note text={note} />
    </div>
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
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        Routing decides which backend serves each role. Automatic is
        cloud-first (free and unknown-cost providers before any local model)
        and never selects an explicitly paid provider; free-only uses only
        providers marked free. Manual mode never silently falls back.
        Offline-only never uses a cloud provider. Reasoning and tools role
        assignments also select per-agent model preferences on Device B.
      </p>
      <ErrorNote text={error} />
      {data && (
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardTitle className="text-base font-medium">Routing rules</CardTitle>
            <CardDescription>
              <p className="text-sm text-muted-foreground">Mode: {data.mode}</p>
            </CardDescription>
          </CardHeader>
          <CardContent className="px-5">
            <form
              className="grid gap-4 sm:grid-cols-2"
              onSubmit={(e) => {
                e.preventDefault();
                const f = new FormData(e.currentTarget);
                const roles: Record<string, string> = {};
                for (const role of [
                  "simple",
                  "conversation",
                  "reasoning",
                  "tools",
                  "coding",
                ]) {
                  const value = String(f.get(role) ?? "").trim();
                  if (value) roles[role] = value;
                }
                save(String(f.get("mode")), roles);
              }}
            >
              <div className="space-y-2 sm:col-span-2">
                <Label htmlFor="routing-mode">Mode</Label>
                <select
                  id="routing-mode"
                  name="mode"
                  defaultValue={data.mode}
                  className="h-10 w-full rounded-xl border border-input bg-background/60 px-3 text-sm outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50"
                >
                  {(data.modes ?? []).map((m: string) => (
                    <option key={m}>{m}</option>
                  ))}
                </select>
              </div>
              {[
                "simple",
                "conversation",
                "reasoning",
                "tools",
                "coding",
              ].map((role) => (
                <div className="space-y-2" key={role}>
                  <Label htmlFor={`routing-${role}`}>{role} target</Label>
                  <Input
                    id={`routing-${role}`}
                    name={role}
                    defaultValue={data.roles?.[role] ?? ""}
                    placeholder="provider or provider:model"
                    maxLength={320}
                    className={inputClass}
                  />
                </div>
              ))}
              <div className="sm:col-span-2">
                <Button type="submit" className="rounded-full px-5">
                  Save routing
                </Button>
              </div>
            </form>
          </CardContent>
        </Card>
      )}
      {data && (
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardTitle className="text-base font-medium">Resolved chain</CardTitle>
          </CardHeader>
          <CardContent className="px-5">
            <pre className="overflow-auto rounded-xl border border-border/60 bg-black/50 p-4 text-xs text-muted-foreground">
              {JSON.stringify(data.resolved, null, 2)}
            </pre>
          </CardContent>
        </Card>
      )}
      <Note text={note} />
    </div>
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
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        Optional local inference add-on only. No local model is required for
        normal cloud-first operation. One local model process at a time; the
        file checksum is verified before it is registered. A missing model
        leaves the deterministic offline rules active.
      </p>
      <ErrorNote text={error} />
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">Local models</CardTitle>
        </CardHeader>
        <CardContent className="space-y-3 px-5">
          {!data?.items?.length && (
            <p className="text-sm text-muted-foreground">
              No local models registered
            </p>
          )}
          {(data?.items ?? []).map((m: any) => (
            <article
              key={m.name}
              className="rounded-2xl border border-border/60 bg-background/40 p-4"
            >
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <strong className="text-sm font-medium">{m.name}</strong>
                    <Badge variant={m.enabled ? "default" : "outline"}>
                      {m.enabled ? "enabled" : "disabled"}
                    </Badge>
                  </div>
                  <p className="mt-1 break-all text-xs text-muted-foreground">
                    {m.path}
                  </p>
                  <p className="text-xs text-muted-foreground">
                    context {m.context} · threads {m.threads} · required{" "}
                    {m.required_mb} MB
                  </p>
                </div>
                <div className="flex flex-wrap gap-2">
                  <Button
                    size="sm"
                    variant={m.enabled ? "outline" : "default"}
                    className="rounded-full"
                    onClick={() =>
                      act("/v1/models/enable", {
                        name: m.name,
                        enabled: !m.enabled,
                      })
                    }
                  >
                    {m.enabled ? "Disable" : "Enable"}
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    className="rounded-full"
                    onClick={() => act("/v1/models/test", { name: m.name })}
                  >
                    Test
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    className="rounded-full"
                    onClick={() => act("/v1/models", { name: m.name }, "DELETE")}
                  >
                    Remove
                  </Button>
                </div>
              </div>
            </article>
          ))}
        </CardContent>
      </Card>
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">
            Add local model
          </CardTitle>
        </CardHeader>
        <CardContent className="px-5">
          <form
            className="grid gap-4 sm:grid-cols-2"
            onSubmit={async (e) => {
              e.preventDefault();
              const form = e.currentTarget;
              const f = new FormData(form);
              const body: any = { name: f.get("name"), path: f.get("path") };
              for (const key of ["context", "threads", "required_mb"]) {
                const value = String(f.get(key) ?? "").trim();
                if (value) body[key] = Number(value);
              }
              if (f.get("command")) body.command = f.get("command");
              await act("/v1/models", body);
              form.reset();
            }}
          >
            <div className="space-y-2">
              <Label htmlFor="model-name">Name</Label>
              <Input
                id="model-name"
                name="name"
                required
                maxLength={64}
                className={inputClass}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="model-path">GGUF path</Label>
              <Input
                id="model-path"
                name="path"
                required
                maxLength={512}
                className={inputClass}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="model-context">Context</Label>
              <Input
                id="model-context"
                name="context"
                type="number"
                min={256}
                max={32768}
                defaultValue={2048}
                className={inputClass}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="model-threads">Threads</Label>
              <Input
                id="model-threads"
                name="threads"
                type="number"
                min={1}
                max={8}
                defaultValue={2}
                className={inputClass}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="model-required">Required MB</Label>
              <Input
                id="model-required"
                name="required_mb"
                type="number"
                min={0}
                max={4096}
                defaultValue={0}
                className={inputClass}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="model-command">llama command (optional)</Label>
              <Input
                id="model-command"
                name="command"
                maxLength={512}
                className={inputClass}
              />
            </div>
            <div className="sm:col-span-2">
              <Button type="submit" className="rounded-full px-5">
                Add
              </Button>
            </div>
          </form>
        </CardContent>
      </Card>
      <Note text={note} />
    </div>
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
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        Embeddings are optional. Each index is versioned by provider, model and
        revision. A chat-model change never forces a reindex.
      </p>
      <ErrorNote text={config.error} />
      {config.data && (
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardTitle className="text-base font-medium">
              Embedding backend
            </CardTitle>
            <CardDescription>
              Current: {config.data.provider} / {config.data.model || "none"} ·{" "}
              {config.data.enabled ? "enabled" : "disabled"}
            </CardDescription>
          </CardHeader>
          <CardContent className="px-5">
            <form
              className="grid gap-4 sm:grid-cols-2"
              onSubmit={(e) => {
                e.preventDefault();
                const f = new FormData(e.currentTarget);
                const body: any = {
                  provider: f.get("provider"),
                  model: f.get("model"),
                  enabled: f.get("enabled") === "on",
                };
                if (f.get("endpoint")) body.endpoint = f.get("endpoint");
                if (f.get("dimensions"))
                  body.dimensions = Number(f.get("dimensions"));
                if (f.get("key")) body.api_key = f.get("key");
                act("/v1/embedding", "PUT", body);
              }}
            >
              <div className="space-y-2">
                <Label htmlFor="embed-provider">Provider</Label>
                <select
                  id="embed-provider"
                  name="provider"
                  defaultValue={config.data.provider}
                  className="h-10 w-full rounded-xl border border-input bg-background/60 px-3 text-sm outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50"
                >
                  {["disabled", "local", "openai", "custom"].map((p) => (
                    <option key={p}>{p}</option>
                  ))}
                </select>
              </div>
              <div className="space-y-2">
                <Label htmlFor="embed-model">Model</Label>
                <Input
                  id="embed-model"
                  name="model"
                  defaultValue={config.data.model}
                  maxLength={256}
                  className={inputClass}
                />
              </div>
              <div className="space-y-2">
                <Label htmlFor="embed-endpoint">Endpoint</Label>
                <Input
                  id="embed-endpoint"
                  name="endpoint"
                  defaultValue={config.data.endpoint}
                  maxLength={1024}
                  className={inputClass}
                />
              </div>
              <div className="space-y-2">
                <Label htmlFor="embed-dimensions">Dimensions</Label>
                <Input
                  id="embed-dimensions"
                  name="dimensions"
                  type="number"
                  min={0}
                  max={4096}
                  defaultValue={config.data.dimensions}
                  className={inputClass}
                />
              </div>
              <div className="space-y-2">
                <Label htmlFor="embed-key">API key</Label>
                <Input
                  id="embed-key"
                  name="key"
                  type="password"
                  autoComplete="off"
                  maxLength={4096}
                  className={inputClass}
                />
              </div>
              <label className="flex items-center gap-2 self-end pb-2 text-sm">
                <input
                  name="enabled"
                  type="checkbox"
                  defaultChecked={config.data.enabled}
                  className="size-4 accent-[var(--primary)]"
                />
                Enabled
              </label>
              <div className="sm:col-span-2">
                <Button type="submit" className="rounded-full px-5">
                  Save backend
                </Button>
              </div>
            </form>
          </CardContent>
        </Card>
      )}
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="flex flex-row items-center justify-between gap-3 px-5">
          <div>
            <CardTitle className="text-base font-medium">Indexes</CardTitle>
            <CardDescription className="mt-1">
              Storage: {indexes.data?.storage?.vectors ?? 0} vectors ·{" "}
              {indexes.data?.storage?.bytes ?? 0} bytes
            </CardDescription>
          </div>
          <Badge variant="secondary">
            {(indexes.data?.items ?? []).length}
          </Badge>
        </CardHeader>
        <CardContent className="space-y-3 px-5">
          <ErrorNote text={indexes.error} />
          {!indexes.data?.items?.length && (
            <p className="text-sm text-muted-foreground">
              No embedding indexes
            </p>
          )}
          {(indexes.data?.items ?? []).map((i: any) => (
            <article
              key={i.id}
              className="rounded-2xl border border-border/60 bg-background/40 p-4"
            >
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <strong className="text-sm font-medium">
                      #{i.id} {i.provider}:{i.model}@{i.revision}
                    </strong>
                    <Badge variant="outline">{i.status}</Badge>
                    {i.active && <Badge>active</Badge>}
                    <span className="text-xs text-muted-foreground">
                      {i.indexed}/{i.total}
                    </span>
                  </div>
                  <p className="mt-1 text-xs text-muted-foreground">
                    {i.dimensions} dimensions · {i.quant} ·{" "}
                    {i.last_error ?? "no error"}
                  </p>
                </div>
                <div className="flex flex-wrap gap-2">
                  <Button
                    size="sm"
                    variant="outline"
                    className="rounded-full"
                    onClick={() =>
                      act("/v1/indexing", "POST", {
                        action: "activate",
                        id: i.id,
                      })
                    }
                  >
                    Activate
                  </Button>
                  <Button
                    size="sm"
                    className="rounded-full"
                    onClick={() =>
                      act("/v1/indexing", "POST", { action: "step", id: i.id })
                    }
                  >
                    Index now
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    className="rounded-full"
                    onClick={() =>
                      act("/v1/indexing", "POST", {
                        action: "rebuild",
                        id: i.id,
                      })
                    }
                  >
                    Rebuild
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    className="rounded-full"
                    onClick={() =>
                      act("/v1/indexing", "POST", {
                        action: "delete",
                        id: i.id,
                      })
                    }
                  >
                    Delete
                  </Button>
                </div>
              </div>
            </article>
          ))}
        </CardContent>
      </Card>
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">Create index</CardTitle>
        </CardHeader>
        <CardContent className="px-5">
          <form
            className="grid gap-4 sm:grid-cols-2"
            onSubmit={(e) => {
              e.preventDefault();
              const form = e.currentTarget;
              const f = new FormData(form);
              act("/v1/indexing", "POST", {
                action: "create",
                provider: f.get("provider"),
                model: f.get("model"),
                revision: f.get("revision") || "1",
                dimensions: Number(f.get("dimensions") || 0),
              });
              form.reset();
            }}
          >
            <div className="space-y-2">
              <Label htmlFor="index-provider">Provider</Label>
              <Input
                id="index-provider"
                name="provider"
                required
                maxLength={64}
                className={inputClass}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="index-model">Model</Label>
              <Input
                id="index-model"
                name="model"
                required
                maxLength={256}
                className={inputClass}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="index-revision">Revision</Label>
              <Input
                id="index-revision"
                name="revision"
                defaultValue="1"
                maxLength={64}
                className={inputClass}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="index-dimensions">Dimensions</Label>
              <Input
                id="index-dimensions"
                name="dimensions"
                type="number"
                min={0}
                max={4096}
                defaultValue={0}
                className={inputClass}
              />
            </div>
            <div className="sm:col-span-2">
              <Button type="submit" className="rounded-full px-5">
                Create
              </Button>
            </div>
          </form>
        </CardContent>
      </Card>
      <Note text={note} />
    </div>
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
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        Shared Google OAuth with minimum scopes. Tokens are sealed and never
        returned. Writes create an approval task and are read back.
      </p>
      <ErrorNote text={error} />
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">
            Connected accounts
          </CardTitle>
        </CardHeader>
        <CardContent className="space-y-3 px-5">
          {!data?.items?.length && (
            <p className="text-sm text-muted-foreground">
              No Google accounts connected
            </p>
          )}
          {(data?.items ?? []).map((a: any) => (
            <article
              key={a.id}
              className="rounded-2xl border border-border/60 bg-background/40 p-4"
            >
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <strong className="text-sm font-medium">
                      #{a.id} {a.email}
                    </strong>
                    <Badge variant={a.revoked ? "destructive" : "default"}>
                      {a.revoked ? "revoked" : "connected"}
                    </Badge>
                  </div>
                  <p className="mt-1 break-all text-xs text-muted-foreground">
                    {a.scopes}
                  </p>
                </div>
                <Button
                  size="sm"
                  variant="outline"
                  className="rounded-full"
                  onClick={() =>
                    act("/v1/google/disconnect", { id: a.id })
                  }
                >
                  Disconnect
                </Button>
              </div>
            </article>
          ))}
        </CardContent>
      </Card>
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">
            Connect account
          </CardTitle>
        </CardHeader>
        <CardContent className="px-5">
          <form
            className="grid gap-4 sm:grid-cols-2"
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
            <div className="space-y-2">
              <Label htmlFor="google-client">Client ID</Label>
              <Input
                id="google-client"
                name="client_id"
                required
                maxLength={256}
                className={inputClass}
              />
            </div>
            <div className="space-y-2">
              <Label htmlFor="google-redirect">Redirect URI</Label>
              <Input
                id="google-redirect"
                name="redirect_uri"
                required
                defaultValue="http://127.0.0.1:8766/callback"
                maxLength={512}
                className={inputClass}
              />
            </div>
            <div className="space-y-2 sm:col-span-2">
              <Label htmlFor="google-scopes">Scopes</Label>
              <Input
                id="google-scopes"
                name="scopes"
                required
                defaultValue="openid email https://www.googleapis.com/auth/calendar"
                maxLength={1024}
                className={inputClass}
              />
            </div>
            <div className="sm:col-span-2">
              <Button type="submit" className="rounded-full px-5">
                Create consent URL
              </Button>
            </div>
          </form>
          {authUrl && (
            <p className="mt-4 text-sm text-muted-foreground">
              Open this URL, then paste the returned code:{" "}
              <a
                href={authUrl}
                target="_blank"
                rel="noreferrer"
                className="text-primary underline underline-offset-4"
              >
                Google consent
              </a>
            </p>
          )}
        </CardContent>
      </Card>
      <div className="grid gap-4 xl:grid-cols-2">
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardTitle className="text-base font-medium">
              Complete connection
            </CardTitle>
          </CardHeader>
          <CardContent className="px-5">
            <form
              className="grid gap-4"
              onSubmit={async (e) => {
                e.preventDefault();
                const form = e.currentTarget;
                const f = new FormData(form);
                const body: any = {
                  code: f.get("code"),
                  state: f.get("state"),
                  client_id: f.get("client_id"),
                };
                if (f.get("client_secret"))
                  body.client_secret = f.get("client_secret");
                await act("/v1/google/complete", body);
                form.reset();
              }}
            >
              <div className="space-y-2">
                <Label htmlFor="google-code">Code</Label>
                <Input
                  id="google-code"
                  name="code"
                  required
                  maxLength={4096}
                  className={inputClass}
                />
              </div>
              <div className="space-y-2">
                <Label htmlFor="google-state">State</Label>
                <Input
                  id="google-state"
                  name="state"
                  required
                  maxLength={32}
                  className={inputClass}
                />
              </div>
              <div className="space-y-2">
                <Label htmlFor="google-complete-client">Client ID</Label>
                <Input
                  id="google-complete-client"
                  name="client_id"
                  required
                  maxLength={256}
                  className={inputClass}
                />
              </div>
              <div className="space-y-2">
                <Label htmlFor="google-secret">
                  Client secret (optional)
                </Label>
                <Input
                  id="google-secret"
                  name="client_secret"
                  type="password"
                  autoComplete="off"
                  maxLength={4096}
                  className={inputClass}
                />
              </div>
              <div>
                <Button type="submit" className="rounded-full px-5">
                  Complete
                </Button>
              </div>
            </form>
          </CardContent>
        </Card>
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardTitle className="text-base font-medium">
              Run a Google action
            </CardTitle>
            <CardDescription>
              A write creates a waiting approval task. A read runs now.
            </CardDescription>
          </CardHeader>
          <CardContent className="px-5">
            <form
              className="grid gap-4"
              onSubmit={async (e) => {
                e.preventDefault();
                const form = e.currentTarget;
                const f = new FormData(form);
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
                form.reset();
              }}
            >
              <div className="space-y-2">
                <Label htmlFor="google-action">Action</Label>
                <Input
                  id="google-action"
                  name="action"
                  required
                  defaultValue="calendar.list"
                  maxLength={64}
                  className={inputClass}
                />
              </div>
              <div className="space-y-2">
                <Label htmlFor="google-account">Account ID</Label>
                <Input
                  id="google-account"
                  name="account_id"
                  type="number"
                  min={1}
                  required
                  className={inputClass}
                />
              </div>
              <div className="space-y-2">
                <Label htmlFor="google-title">Title for a write</Label>
                <Input
                  id="google-title"
                  name="title"
                  maxLength={512}
                  className={inputClass}
                />
              </div>
              <div className="space-y-2">
                <Label htmlFor="google-args">Arguments JSON</Label>
                <Textarea
                  id="google-args"
                  name="args"
                  defaultValue="{}"
                  maxLength={16000}
                  className="min-h-24 bg-background/60"
                />
              </div>
              <div>
                <Button type="submit" className="rounded-full px-5">
                  Run
                </Button>
              </div>
            </form>
          </CardContent>
        </Card>
      </div>
      <Note text={note} />
    </div>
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
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        Reminders are local and durable. They survive a restart and an offline
        period.
      </p>
      <ErrorNote text={error} />
      <div className="grid gap-4 xl:grid-cols-2">
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardTitle className="text-base font-medium">Reminders</CardTitle>
          </CardHeader>
          <CardContent className="px-5">
            <pre className="max-h-[420px] overflow-auto rounded-xl border border-border/60 bg-black/50 p-4 text-xs text-muted-foreground">
              {JSON.stringify(data?.items ?? data ?? [], null, 2)}
            </pre>
          </CardContent>
        </Card>
        <div className="space-y-4">
          <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
            <CardHeader className="px-5">
              <CardTitle className="text-base font-medium">
                Add reminder
              </CardTitle>
            </CardHeader>
            <CardContent className="px-5">
              <form
                className="grid gap-4"
                onSubmit={(e) => {
                  e.preventDefault();
                  const form = e.currentTarget;
                  const f = new FormData(form);
                  act("POST", { when: f.get("when"), text: f.get("text") });
                  form.reset();
                }}
              >
                <div className="space-y-2">
                  <Label htmlFor="reminder-when">When</Label>
                  <Input
                    id="reminder-when"
                    name="when"
                    required
                    placeholder="tomorrow 09:00"
                    maxLength={128}
                    className={inputClass}
                  />
                </div>
                <div className="space-y-2">
                  <Label htmlFor="reminder-text">Text</Label>
                  <Input
                    id="reminder-text"
                    name="text"
                    required
                    maxLength={512}
                    className={inputClass}
                  />
                </div>
                <div>
                  <Button type="submit" className="rounded-full px-5">
                    Add reminder
                  </Button>
                </div>
              </form>
            </CardContent>
          </Card>
          <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
            <CardHeader className="px-5">
              <CardTitle className="text-base font-medium">
                Cancel reminder
              </CardTitle>
            </CardHeader>
            <CardContent className="px-5">
              <form
                className="grid gap-4"
                onSubmit={(e) => {
                  e.preventDefault();
                  const form = e.currentTarget;
                  const f = new FormData(form);
                  act("DELETE", { id: Number(f.get("id")) });
                  form.reset();
                }}
              >
                <div className="space-y-2">
                  <Label htmlFor="reminder-id">Reminder ID</Label>
                  <Input
                    id="reminder-id"
                    name="id"
                    type="number"
                    min={1}
                    required
                    className={inputClass}
                  />
                </div>
                <div>
                  <Button
                    type="submit"
                    variant="outline"
                    className="rounded-full px-5"
                  >
                    Cancel reminder
                  </Button>
                </div>
              </form>
            </CardContent>
          </Card>
        </div>
      </div>
      <Note text={note} />
    </div>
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
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        Encrypted backup is automatic when Supabase is configured. A restore
        must target a fresh database and is verified before use.
      </p>
      <ErrorNote text={error} />
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">Backup status</CardTitle>
        </CardHeader>
        <CardContent className="space-y-3 px-5">
          {data && (
            <div className="grid gap-3 sm:grid-cols-2">
              <div className="rounded-2xl border border-border/60 bg-background/40 px-4 py-3">
                <p className="text-sm">Configured: {data.configured ? "yes" : "no"}</p>
              </div>
              <div className="rounded-2xl border border-border/60 bg-background/40 px-4 py-3">
                <p className="text-sm">
                  Last attempt: {data.last_attempt || "never"} · Last success:{" "}
                  {data.last_success || "never"}
                </p>
              </div>
              <div className="rounded-2xl border border-border/60 bg-background/40 px-4 py-3">
                <p className="text-sm">
                  Health: {data.ok ? "ok" : "not ok"} · Pending operations:{" "}
                  {data.pending_ops}
                </p>
              </div>
              {data.error && (
                <div className="rounded-2xl border border-destructive/30 bg-destructive/10 px-4 py-3">
                  <p className="text-sm text-red-200">Last error: {data.error}</p>
                </div>
              )}
            </div>
          )}
          <div className="flex flex-wrap gap-2">
            <Button
              className="rounded-full"
              onClick={() => act("/v1/admin/sync", {})}
            >
              Sync now
            </Button>
            <Button
              variant="outline"
              className="rounded-full"
              onClick={() => act("/v1/admin/backup", {})}
            >
              Local snapshot
            </Button>
          </div>
          <Note text={note} />
        </CardContent>
      </Card>
    </div>
  );
}

export function SettingsPanel({ token }: { token: string }) {
  const { data, error } = useJson(token, "/v1/settings");
  const rows: [string, React.ReactNode][] = data
    ? [
        ["Telegram", data.telegram ? "configured" : "not configured"],
        ["Voice engine", data.voice ? "configured" : "not configured"],
        ["Cloud", data.cloud ? "enabled" : "disabled"],
        ["Supabase sync", data.sync ? "configured" : "not configured"],
        ["LAN", data.lan ? "enabled" : "disabled"],
        [
          "Worker repositories",
          data.worker_repos ? "configured" : "not configured",
        ],
        [
          "Providers",
          `${data.providers} · Local models: ${data.local_models} · Google accounts: ${data.google_accounts}`,
        ],
        [
          "Active index",
          data.active_index
            ? `${data.active_index.model} (${data.active_index.status})`
            : "none",
        ],
      ]
    : [];
  return (
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        These values come from the live gateway. A missing service is shown as
        unavailable, never as a fake success.
      </p>
      <ErrorNote text={error} />
      {data && (
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardTitle className="text-base font-medium">
              Gateway settings
            </CardTitle>
          </CardHeader>
          <CardContent className="space-y-3 px-5">
            <div className="grid gap-2 sm:grid-cols-2">
              {rows.map(([label, value]) => (
                <div
                  key={label}
                  className="flex items-center justify-between gap-3 rounded-xl border border-border/60 bg-background/40 px-4 py-2.5 text-sm"
                >
                  <span className="text-muted-foreground">{label}</span>
                  <span className="text-right font-medium">{value}</span>
                </div>
              ))}
            </div>
            <div className="space-y-2 rounded-2xl border border-border/60 bg-background/40 p-4">
              <h2 className="text-sm font-medium">Privacy</h2>
              <p className="text-sm text-muted-foreground">
                Vault values to cloud:{" "}
                {data.privacy?.vault_cloud ? "yes" : "never"}
              </p>
              <p className="text-sm text-muted-foreground">
                Private phone audio local by default:{" "}
                {data.privacy?.local_audio_default ? "yes" : "no"}
              </p>
              <p className="text-sm text-muted-foreground">
                Credentials returned by APIs:{" "}
                {data.privacy?.credentials_returned ? "yes" : "never"}
              </p>
            </div>
          </CardContent>
        </Card>
      )}
    </div>
  );
}
