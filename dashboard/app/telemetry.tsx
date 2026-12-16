"use client";

import { useEffect, useState } from "react";
import { RefreshCw } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";

type Endpoint = {
  status: number;
  ok: boolean;
  data?: unknown;
  error?: string;
};
type TelemetryData = {
  fetched_at: string;
  endpoints: Record<string, Endpoint>;
};
type Snapshot = { revision: number; ts: string; full_snapshot: boolean };
type Mail = { id: string; kind: string; text: string; result?: string };

const REPORT_GROUPS = [
  "Health",
  "Queues",
  "Errors",
  "Facts",
  "Chunks",
  "Reminders",
  "Schedules",
  "Progress",
  "Transcripts",
  "Nodes",
  "Policies",
  "MCP servers",
  "Spend caps",
];

const ENDPOINT_GROUPS: { label: string; paths: string[] }[] = [
  {
    label: "Core",
    paths: [
      "/v1/status",
      "/v1/doctor",
      "/v1/telemetry",
      "/v1/settings",
      "/v1/backup/status",
    ],
  },
  {
    label: "Work",
    paths: [
      "/v1/tasks",
      "/v1/jobs",
      "/v1/workers",
      "/v1/patches",
      "/v1/workflows",
      "/v1/brief",
    ],
  },
  {
    label: "Memory",
    paths: ["/v1/decisions", "/v1/conflicts", "/v1/reminders", "/v1/schedules"],
  },
  {
    label: "Models",
    paths: [
      "/v1/providers",
      "/v1/routing",
      "/v1/embedding",
      "/v1/models",
      "/v1/indexing",
    ],
  },
  {
    label: "Integrations",
    paths: ["/v1/google/accounts", "/v1/integrations", "/v1/nodes"],
  },
];

function field(data: unknown, key: string): string {
  if (!data || typeof data !== "object") return "";
  const value = (data as Record<string, unknown>)[key];
  return typeof value === "string" || typeof value === "number"
    ? String(value)
    : "";
}

function obj(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

function text(value: unknown, fallback = "—"): string {
  return typeof value === "number" || (typeof value === "string" && value)
    ? String(value)
    : fallback;
}

function money(micros: unknown): string {
  return typeof micros === "number"
    ? "$" + (micros / 1_000_000).toFixed(4)
    : "—";
}

function duration(seconds: unknown): string {
  if (typeof seconds !== "number" || seconds < 0) return "—";
  const days = Math.floor(seconds / 86400);
  const hours = Math.floor((seconds % 86400) / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  if (days) return `${days}d ${hours}h`;
  if (hours) return `${hours}h ${minutes}m`;
  return `${minutes}m`;
}

export default function Telemetry({
  token,
  report,
  stamp,
  heartbeat,
  heartbeats,
  snapshots,
  history,
  offline,
}: {
  token: string;
  report: Record<string, string[]>;
  stamp: string;
  heartbeat: string;
  heartbeats: { ts?: string }[];
  snapshots: Snapshot[];
  history: Mail[];
  offline: boolean;
}) {
  const [data, setData] = useState<TelemetryData>();
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [tick, refresh] = useState(0);

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    async function load() {
      try {
        const response = await fetch("/api/telemetry", {
          headers: { Authorization: "Bearer " + token },
          cache: "no-store",
          signal: AbortSignal.timeout(28000),
        });
        if (stopped) return;
        if (response.status === 503) {
          setError(
            "Direct mode is off. Gateway telemetry needs JARVIS_GATEWAY_URL and JARVIS_GATEWAY_TOKEN on the server.",
          );
        } else if (response.status === 401) {
          setError("Access denied.");
        } else if (!response.ok) {
          setError("Telemetry request failed.");
        } else {
          setData(await response.json());
          setError("");
        }
      } catch {
        if (!stopped) setError("Telemetry request failed.");
      } finally {
        if (!stopped) setLoading(false);
      }
      if (!stopped) timer = setTimeout(load, 10000);
    }
    load();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [token, tick]);

  const endpoints = data?.endpoints ?? {};
  const status = endpoints["/v1/status"]?.data;
  const reportGroups = Array.from(
    new Set([...REPORT_GROUPS, ...Object.keys(report)]),
  );
  const reportCount = reportGroups.reduce(
    (sum, group) => sum + (report[group]?.length ?? 0),
    0,
  );
  const okCount = Object.values(endpoints).filter((e) => e.ok).length;
  const endpointCount = Object.keys(endpoints).length;
  const telemetryEndpoint = endpoints["/v1/telemetry"];
  const telemetryData = obj(telemetryEndpoint?.data);
  const device = obj(telemetryData.device);
  const battery = obj(device.battery);
  const cpu = obj(device.cpu);
  const memory = obj(device.memory);
  const storage = obj(device.storage);
  const api = obj(telemetryData.api);
  const budget = obj(api.budget);
  const health = obj(api.provider_health);
  const zones = Array.isArray(device.thermal_zones)
    ? device.thermal_zones.map(obj)
    : [];

  return (
    <div className="space-y-4">
      <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardDescription>Gateway status</CardDescription>
            <CardTitle className="text-2xl font-medium">
              {field(status, "status") || (loading ? "Loading" : "Unknown")}
            </CardTitle>
          </CardHeader>
          <CardContent className="px-5 text-xs text-muted-foreground">
            {endpointCount
              ? `${okCount} of ${endpointCount} endpoints answered`
              : "No gateway telemetry yet"}
          </CardContent>
        </Card>
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardDescription>Last heartbeat</CardDescription>
            <CardTitle className="text-lg font-medium break-all">
              {heartbeat || "Unknown"}
            </CardTitle>
          </CardHeader>
          <CardContent className="px-5 text-xs text-muted-foreground">
            {heartbeats.length} stored heartbeat
            {heartbeats.length === 1 ? "" : "s"}
          </CardContent>
        </Card>
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardDescription>Device report</CardDescription>
            <CardTitle className="text-lg font-medium break-all">
              {stamp || "Waiting"}
            </CardTitle>
          </CardHeader>
          <CardContent className="px-5 text-xs text-muted-foreground">
            {reportCount} reported {reportCount === 1 ? "entry" : "entries"}
          </CardContent>
        </Card>
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardDescription>Snapshots</CardDescription>
            <CardTitle className="text-2xl font-medium">
              {snapshots.length}
            </CardTitle>
          </CardHeader>
          <CardContent className="px-5 text-xs text-muted-foreground">
            {history.length} recent request{history.length === 1 ? "" : "s"}
          </CardContent>
        </Card>
      </div>

      {error && (
        <output className="block rounded-xl border border-amber-400/25 bg-amber-400/10 px-4 py-3 text-sm text-amber-200">
          {error}
        </output>
      )}
      {offline && (
        <output className="block rounded-xl border border-amber-400/25 bg-amber-400/10 px-4 py-3 text-sm text-amber-200">
          Refresh failed. Displayed relay data may be stale.
        </output>
      )}

      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-3 px-5">
          <div>
            <CardTitle className="text-base font-medium">
              Device telemetry
            </CardTitle>
            <CardDescription>
              Battery, temperature, CPU, memory, storage and API use from the
              phone gateway.
            </CardDescription>
          </div>
          <Badge variant={telemetryEndpoint?.ok ? "default" : "secondary"}>
            {telemetryEndpoint?.ok
              ? "live"
              : telemetryEndpoint?.error ?? (loading ? "loading" : "unavailable")}
          </Badge>
        </CardHeader>
        <CardContent className="space-y-3 px-5">
          {!telemetryEndpoint?.ok && (
            <p className="text-sm text-muted-foreground">
              Device telemetry is not available. Update the gateway so it
              exposes /v1/telemetry.
            </p>
          )}
          <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
            <div className="rounded-2xl border border-border/60 bg-background/40 p-4">
              <p className="text-xs text-muted-foreground">Battery</p>
              <p className="mt-1 text-2xl font-medium">
                {text(battery.percent)}%
              </p>
              <p className="mt-1 text-xs text-muted-foreground">
                {text(battery.status, "status unknown")} ·{" "}
                {battery.charging ? "charging" : "not charging"} ·{" "}
                {text(battery.temperature_c)}°C
              </p>
            </div>
            <div className="rounded-2xl border border-border/60 bg-background/40 p-4">
              <p className="text-xs text-muted-foreground">Temperature</p>
              <p className="mt-1 text-2xl font-medium">
                {text(device.temperature_c)}°C
              </p>
              <p className="mt-1 text-xs text-muted-foreground">
                {zones.length
                  ? zones
                      .slice(0, 3)
                      .map(
                        (zone) =>
                          `${text(zone.type, "zone")} ${text(zone.temperature_c)}°C`,
                      )
                      .join(" · ")
                  : "No thermal zones reported"}
              </p>
            </div>
            <div className="rounded-2xl border border-border/60 bg-background/40 p-4">
              <p className="text-xs text-muted-foreground">CPU</p>
              <p className="mt-1 text-2xl font-medium">
                {text(cpu.usage_percent)}%
              </p>
              <p className="mt-1 text-xs text-muted-foreground">
                {text(cpu.cores)} cores · load {text(cpu.load_1m)} /{" "}
                {text(cpu.load_5m)} / {text(cpu.load_15m)}
              </p>
            </div>
            <div className="rounded-2xl border border-border/60 bg-background/40 p-4">
              <p className="text-xs text-muted-foreground">Memory</p>
              <p className="mt-1 text-2xl font-medium">
                {text(memory.available_mb)} MB free
              </p>
              <p className="mt-1 text-xs text-muted-foreground">
                of {text(memory.total_mb)} MB · swap{" "}
                {text(memory.swap_free_mb)} / {text(memory.swap_total_mb)} MB
                free
              </p>
            </div>
            <div className="rounded-2xl border border-border/60 bg-background/40 p-4">
              <p className="text-xs text-muted-foreground">Storage</p>
              <p className="mt-1 text-2xl font-medium">
                {text(storage.free_mb)} MB free
              </p>
              <p className="mt-1 text-xs text-muted-foreground">
                of {text(storage.total_mb)} MB
              </p>
            </div>
            <div className="rounded-2xl border border-border/60 bg-background/40 p-4">
              <p className="text-xs text-muted-foreground">API usage today</p>
              <p className="mt-1 text-2xl font-medium">
                {text(budget.tokens_used)} / {text(budget.tokens_cap)}
              </p>
              <p className="mt-1 text-xs text-muted-foreground">
                tokens · {money(budget.micros_used)} /{" "}
                {money(budget.micros_cap)} · cloud{" "}
                {api.cloud_enabled ? "on" : "off"} ·{" "}
                {text(api.routing_mode, "automatic")}
              </p>
            </div>
            <div className="rounded-2xl border border-border/60 bg-background/40 p-4">
              <p className="text-xs text-muted-foreground">Provider health</p>
              <p className="mt-1 text-2xl font-medium">
                {text(health.state, "No calls yet")}
              </p>
              <p className="mt-1 text-xs text-muted-foreground">
                {text(health.provider, "No provider recorded")}
                {health.reason ? ` · ${text(health.reason)}` : ""}
                {typeof health.quota_hits === "number"
                  ? ` · quota hits ${health.quota_hits}`
                  : ""}
              </p>
            </div>
            <div className="rounded-2xl border border-border/60 bg-background/40 p-4">
              <p className="text-xs text-muted-foreground">Uptime</p>
              <p className="mt-1 text-2xl font-medium">
                {duration(device.uptime_s)}
              </p>
              <p className="mt-1 text-xs text-muted-foreground">
                Gateway device uptime
              </p>
            </div>
          </div>
        </CardContent>
      </Card>

      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-3 px-5">
          <div>
            <CardTitle className="text-base font-medium">
              Phone report telemetry
            </CardTitle>
            <CardDescription>
              Every encrypted report group from the phone.
            </CardDescription>
          </div>
          <Badge variant="secondary">{reportCount} entries</Badge>
        </CardHeader>
        <CardContent className="grid gap-3 px-5 md:grid-cols-2">
          {reportGroups.map((group) => {
            const entries = report[group] ?? [];
            return (
              <div
                key={group}
                className="rounded-2xl border border-border/60 bg-background/40 p-4"
              >
                <div className="flex items-center justify-between gap-2">
                  <h3 className="text-sm font-medium">{group}</h3>
                  <Badge variant="secondary">{entries.length}</Badge>
                </div>
                {!entries.length ? (
                  <p className="mt-2 text-sm text-muted-foreground">
                    No reported entries
                  </p>
                ) : (
                  <ul className="mt-2 space-y-1.5 text-sm text-muted-foreground">
                    {entries.map((text, index) => (
                      <li key={index + text} className="break-words">
                        {text}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            );
          })}
        </CardContent>
      </Card>

      <div className="grid gap-4 lg:grid-cols-2">
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="flex flex-row items-center justify-between gap-3 px-5">
            <div>
              <CardTitle className="text-base font-medium">Heartbeats</CardTitle>
              <CardDescription>Stored device heartbeat times.</CardDescription>
            </div>
            <Badge variant="secondary">{heartbeats.length}</Badge>
          </CardHeader>
          <CardContent className="space-y-2 px-5">
            {!heartbeats.length && (
              <p className="text-sm text-muted-foreground">No heartbeats</p>
            )}
            {heartbeats.slice(0, 20).map((beat, index) => (
              <p
                key={index + (beat.ts ?? "")}
                className="rounded-xl border border-border/60 bg-background/40 px-3 py-2 font-mono text-xs text-muted-foreground"
              >
                {beat.ts ?? "unknown time"}
              </p>
            ))}
          </CardContent>
        </Card>

        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="flex flex-row items-center justify-between gap-3 px-5">
            <div>
              <CardTitle className="text-base font-medium">Snapshots</CardTitle>
              <CardDescription>Encrypted backup snapshot records.</CardDescription>
            </div>
            <Badge variant="secondary">{snapshots.length}</Badge>
          </CardHeader>
          <CardContent className="space-y-2 px-5">
            {!snapshots.length && (
              <p className="text-sm text-muted-foreground">No snapshots</p>
            )}
            {snapshots.map((snapshot) => (
              <div
                key={snapshot.revision}
                className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border/60 bg-background/40 px-3 py-2 text-xs text-muted-foreground"
              >
                <span className="font-mono">revision {snapshot.revision}</span>
                <span className="font-mono">{snapshot.ts}</span>
                <Badge variant={snapshot.full_snapshot ? "default" : "secondary"}>
                  {snapshot.full_snapshot ? "full" : "incremental"}
                </Badge>
              </div>
            ))}
          </CardContent>
        </Card>
      </div>

      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-3 px-5">
          <div>
            <CardTitle className="text-base font-medium">
              Gateway telemetry
            </CardTitle>
            <CardDescription>
              Every read-only gateway endpoint, refreshed every 10 seconds.
              {data?.fetched_at ? ` Last read ${data.fetched_at}.` : ""}
            </CardDescription>
          </div>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => refresh((n) => n + 1)}
          >
            <RefreshCw className="size-4" aria-hidden="true" />
            Refresh
          </Button>
        </CardHeader>
        <CardContent className="space-y-5 px-5">
          {ENDPOINT_GROUPS.map((group) => (
            <section key={group.label} className="space-y-3">
              <h3 className="text-xs font-medium uppercase tracking-[0.18em] text-muted-foreground">
                {group.label}
              </h3>
              <div className="grid gap-3 xl:grid-cols-2">
                {group.paths.map((path) => {
                  const endpoint = endpoints[path];
                  return (
                    <div
                      key={path}
                      className="rounded-2xl border border-border/60 bg-background/40 p-4"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <h4 className="font-mono text-sm">{path}</h4>
                        <Badge
                          variant={
                            !endpoint
                              ? "secondary"
                              : endpoint.ok
                                ? "default"
                                : "destructive"
                          }
                        >
                          {!endpoint
                            ? loading
                              ? "loading"
                              : "not fetched"
                            : endpoint.ok
                              ? endpoint.status
                              : (endpoint.error ?? endpoint.status)}
                        </Badge>
                      </div>
                      {endpoint?.data !== undefined && (
                        <pre className="mt-3 max-h-72 overflow-auto rounded-xl border border-border/50 bg-black/40 p-3 font-mono text-xs leading-relaxed text-muted-foreground">
                          {JSON.stringify(endpoint.data, null, 2)}
                        </pre>
                      )}
                      {endpoint && endpoint.data === undefined && (
                        <p className="mt-3 text-sm text-muted-foreground">
                          {endpoint.error ?? "No data"}
                        </p>
                      )}
                    </div>
                  );
                })}
              </div>
            </section>
          ))}
        </CardContent>
      </Card>

      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="flex flex-row items-center justify-between gap-3 px-5">
          <div>
            <CardTitle className="text-base font-medium">
              Recent requests
            </CardTitle>
            <CardDescription>Encrypted relay requests and results.</CardDescription>
          </div>
          <Badge variant="secondary">{history.length}</Badge>
        </CardHeader>
        <CardContent className="space-y-3 px-5">
          {!history.length && (
            <p className="text-sm text-muted-foreground">No recent requests</p>
          )}
          {history.map((m) => (
            <article
              key={m.id}
              className="rounded-2xl border border-border/60 bg-background/40 p-4"
            >
              <strong className="text-xs uppercase tracking-[0.16em] text-primary">
                {m.kind}
              </strong>
              <p className="mt-1 text-sm">{m.text}</p>
              {m.result && (
                <p className="mt-2 text-sm text-muted-foreground">{m.result}</p>
              )}
            </article>
          ))}
        </CardContent>
      </Card>
    </div>
  );
}
