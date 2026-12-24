"use client";

import { useCallback, useEffect, useState } from "react";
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

type Any = Record<string, any>;

const CACHE_KEY = "projectx.devices.last";

function fmt(value: unknown, suffix = ""): string {
  if (value === null || value === undefined) return "unavailable";
  if (typeof value === "boolean") return value ? "yes" : "no";
  if (typeof value === "number") {
    const text = Number.isInteger(value) ? String(value) : value.toFixed(1);
    return text + suffix;
  }
  if (typeof value === "string") return value;
  return JSON.stringify(value);
}

function when(ts: unknown): string {
  if (typeof ts !== "number" || ts <= 0) return "unknown";
  const ms = ts > 1e12 ? ts : ts * 1000;
  return new Date(ms).toLocaleString();
}

function Field({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-baseline justify-between gap-3 border-b border-border/40 py-1.5 text-sm last:border-0">
      <span className="text-muted-foreground">{label}</span>
      <span className="text-right font-mono text-xs">{value}</span>
    </div>
  );
}

export default function Devices({ token }: { token: string }) {
  const [data, setData] = useState<Any | null>(null);
  const [cachedAt, setCachedAt] = useState<number | null>(null);
  const [stale, setStale] = useState(false);
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [detail, setDetail] = useState("");
  const [logs, setLogs] = useState<string[] | null>(null);
  const [names, setNames] = useState<Record<string, string>>({});

  const load = useCallback(async () => {
    try {
      const response = await fetch("/api/direct?path=/v1/devices", {
        headers: { Authorization: "Bearer " + token },
        cache: "no-store",
        signal: AbortSignal.timeout(15000),
      });
      if (response.status === 503) {
        setNote("Direct mode is off. Set JARVIS_GATEWAY_URL on the server.");
        return;
      }
      if (!response.ok) throw Error();
      const next = await response.json();
      setData(next);
      setStale(false);
      setCachedAt(Date.now());
      setNames({
        core: String(next?.devices?.[0]?.name ?? ""),
        cortex: String(next?.devices?.[1]?.name ?? ""),
      });
      try {
        localStorage.setItem(
          CACHE_KEY,
          JSON.stringify({ at: Date.now(), data: next }),
        );
      } catch {
        // Storage can be full or blocked; live data still shows.
      }
    } catch {
      try {
        const saved = localStorage.getItem(CACHE_KEY);
        if (saved) {
          const parsed = JSON.parse(saved);
          if (parsed?.data) {
            setData(parsed.data);
            setCachedAt(Number(parsed.at) || null);
            setStale(true);
            setNote(
              "Primary X Core is unreachable. Showing last-known dataset with timestamp.",
            );
            return;
          }
        }
      } catch {
        // Ignore corrupt cache.
      }
      setStale(true);
      setNote("Primary X Core is unreachable and no cached telemetry exists.");
    }
  }, [token]);

  useEffect(() => {
    load();
    const timer = setInterval(load, 10000);
    return () => clearInterval(timer);
  }, [load]);

  async function act(body: Any, confirmText?: string) {
    if (confirmText && !window.confirm(confirmText)) return;
    setBusy(true);
    setNote("");
    setDetail("");
    setLogs(null);
    try {
      const response = await fetch("/api/direct", {
        method: "POST",
        headers: {
          Authorization: "Bearer " + token,
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ path: "/v1/devices", body }),
        cache: "no-store",
        signal: AbortSignal.timeout(30000),
      });
      const payload = await response.json().catch(() => ({}));
      if (!response.ok) {
        setNote(
          `Action failed: ${payload?.error ?? response.status}`,
        );
        return;
      }
      if (payload?.ok === false) {
        setNote(String(payload?.error ?? "Action not supported."));
      } else {
        setNote("Action completed.");
      }
      if (Array.isArray(payload?.lines)) {
        setLogs(payload.lines.map(String));
      } else if (payload?.action === "diagnostics" || payload?.action === "logs") {
        setDetail(JSON.stringify(payload, null, 2));
      }
      await load();
    } catch {
      setNote("Action failed. Primary is unreachable.");
    } finally {
      setBusy(false);
    }
  }

  async function rename(kind: string) {
    const name = (names[kind] ?? "").trim();
    if (!name || name.length > 64) {
      setNote("Name must be 1 to 64 characters.");
      return;
    }
    await act({ action: "rename", target: kind, name });
  }

  const devices: Any[] = Array.isArray(data?.devices) ? data.devices : [];
  const actions: Any = data?.actions ?? {};

  return (
    <div className="space-y-4">
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">
            Device registry
          </CardTitle>
          <CardDescription>
            X Core telemetry is local to the gateway. X Cortex telemetry comes
            only from the paired mutual-TLS peer. Null values are unavailable,
            not simulated.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-3 px-5">
          <div className="flex flex-wrap items-center gap-2">
            <Button size="sm" onClick={load} disabled={busy}>
              Refresh status
            </Button>
            <Badge variant={stale ? "destructive" : "secondary"}>
              {stale
                ? `Stale since ${cachedAt ? when(cachedAt) : "unknown"}`
                : cachedAt
                  ? `Updated ${when(cachedAt)}`
                  : "Loading"}
            </Badge>
            <span className="text-xs text-muted-foreground">
              Dataset timestamp: {when(data?.ts)}
            </span>
          </div>
          {note && (
            <output className="block rounded-xl border border-amber-400/25 bg-amber-400/10 px-4 py-3 text-sm text-amber-200">
              {note}
            </output>
          )}
        </CardContent>
      </Card>

      <div className="grid gap-4 xl:grid-cols-2">
        {devices.map((d) => {
          const kind = d.role === "primary" ? "core" : "cortex";
          const live = d.connection_status === "live";
          const needsConfirm = kind === "cortex";
          return (
            <Card
              key={d.id}
              className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none"
            >
              <CardHeader className="px-5">
                <div className="flex flex-wrap items-center gap-2">
                  <CardTitle className="text-base font-medium">
                    {d.name}
                  </CardTitle>
                  <Badge variant="secondary">
                    {d.role === "primary" ? "Primary" : "Secondary"}
                  </Badge>
                  <Badge variant={live ? "default" : "destructive"}>
                    {String(d.connection_status)}
                  </Badge>
                  {d.stale && <Badge variant="destructive">stale</Badge>}
                </div>
                <CardDescription>
                  {d.runtime} {fmt(d.runtime_version, "")} · last heartbeat{" "}
                  {when(d.last_heartbeat)} · fetched {when(d.fetched_at)}
                </CardDescription>
              </CardHeader>
              <CardContent className="space-y-3 px-5">
                <div>
                  <Field label="Device name" value={fmt(d.name)} />
                  <Field label="Role" value={fmt(d.role)} />
                  <Field label="Connection" value={fmt(d.connection_status)} />
                  <Field label="CPU utilization" value={fmt(d.cpu_usage_percent, "%")} />
                  <Field label="RAM used / available / total" value={`${fmt(d.ram_used_mb, " MB")} / ${fmt(d.ram_available_mb, " MB")} / ${fmt(d.ram_total_mb, " MB")}`} />
                  <Field label="Process RSS / peak" value={`${fmt(d.process_rss_mb, " MB")} / ${fmt(d.process_peak_rss_mb, " MB")}`} />
                  <Field label="Storage free / total" value={`${fmt(d.storage_free_mb, " MB")} / ${fmt(d.storage_total_mb, " MB")}`} />
                  <Field label="Battery" value={`${fmt(d.battery_percent, "%")} · charging ${fmt(d.charging)}`} />
                  <Field label="Battery temperature" value={fmt(d.battery_temperature_c, " °C")} />
                  <Field label="CPU temperature" value={fmt(d.cpu_temperature_c, " °C")} />
                  <Field label="Runtime uptime" value={fmt(d.uptime_s, " s")} />
                  <Field label="Network latency" value={fmt(d.network_latency_ms, " ms")} />
                  <Field label="Active processes" value={fmt(d.active_processes)} />
                  <Field label="Active jobs / tasks" value={`${fmt(d.active_jobs)} / ${fmt(d.active_tasks)}`} />
                  <Field label="Current workload" value={fmt(d.workload)} />
                  <Field label="Resource governor profile" value={fmt(d.resource_profile)} />
                  <Field label="Service health" value={fmt(d.service_health)} />
                  <Field label="Synchronization" value={fmt(d.sync)} />
                  {kind === "cortex" && d.peer_error && (
                    <Field label="Peer error" value={fmt(d.peer_error)} />
                  )}
                </div>

                <div className="rounded-xl border border-border/60 bg-background/40 p-3">
                  <label className="text-xs uppercase tracking-[0.16em] text-muted-foreground">
                    Rename {kind === "core" ? "X Core" : "X Cortex"}
                  </label>
                  <div className="mt-2 flex gap-2">
                    <Input
                      value={names[kind] ?? ""}
                      maxLength={64}
                      onChange={(e) =>
                        setNames((n) => ({ ...n, [kind]: e.target.value }))
                      }
                      aria-label={`Name for ${kind}`}
                    />
                    <Button
                      size="sm"
                      onClick={() => rename(kind)}
                      disabled={busy}
                    >
                      Rename
                    </Button>
                  </div>
                  {kind === "cortex" && (
                    <p className="mt-1 text-xs text-muted-foreground">
                      Cortex names are stored in the X Core gateway registry.
                    </p>
                  )}
                </div>

                <div className="flex flex-wrap gap-2">
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={busy}
                    onClick={() => act({ action: "diagnostics", target: kind })}
                  >
                    Run diagnostics
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={busy}
                    onClick={() => act({ action: "pause_workloads", target: kind })}
                  >
                    Pause workloads
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={busy}
                    onClick={() => act({ action: "resume_workloads", target: kind })}
                  >
                    Resume workloads
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={busy}
                    onClick={() => act({ action: "logs", target: kind })}
                  >
                    View sanitized logs
                  </Button>
                  {kind === "cortex" && (
                    <>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={busy}
                        onClick={() => act({ action: "sync", target: kind })}
                      >
                        Trigger sync
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={busy}
                        onClick={() =>
                          act(
                            { action: "rebuild_graph", target: kind, confirm: true },
                            "Rebuild derived graph indexes on X Cortex and replay all canonical changes?",
                          )
                        }
                      >
                        Rebuild graph
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={busy}
                        onClick={() => act({ action: "reconnect", target: kind })}
                      >
                        Reconnect
                      </Button>
                    </>
                  )}
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={busy || !actions.restart_service}
                    onClick={() => act({ action: "restart_service", target: kind })}
                    title="Restart over the network is not supported"
                  >
                    Restart service
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={busy || !actions.resource_profile}
                    onClick={() => act({ action: "resource_profile", target: kind })}
                    title="Resource profile is set on the device"
                  >
                    Change resource profile
                  </Button>
                  {needsConfirm && (
                    <Button
                      size="sm"
                      variant="destructive"
                      disabled={busy || !actions.remove_device}
                      onClick={() =>
                        act(
                          { action: "remove_device", target: kind, confirm: true },
                          "Remove this trusted device?",
                        )
                      }
                    >
                      Remove trusted device
                    </Button>
                  )}
                </div>
              </CardContent>
            </Card>
          );
        })}
      </div>

      {Array.isArray(data?.nodes) && data.nodes.length > 0 && (
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardTitle className="text-base font-medium">
              Additional registered nodes
            </CardTitle>
            <CardDescription>
              Future authorized compute nodes. Telemetry is not yet reported.
            </CardDescription>
          </CardHeader>
          <CardContent className="space-y-2 px-5 text-sm">
            {data.nodes.map((n: Any) => (
              <div key={String(n.id)} className="flex items-center gap-2">
                <span className="font-mono text-xs">{String(n.id)}</span>
                <Badge variant="outline">{String(n.role)}</Badge>
                <Badge variant="secondary">{String(n.connection_status)}</Badge>
              </div>
            ))}
          </CardContent>
        </Card>
      )}

      {logs && (
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardTitle className="text-base font-medium">
              Sanitized logs
            </CardTitle>
            <CardDescription>
              Secret-like lines are removed on the device. At most 100 lines.
            </CardDescription>
          </CardHeader>
          <CardContent className="px-5">
            {!logs.length ? (
              <p className="text-sm text-muted-foreground">
                No log lines available.
              </p>
            ) : (
              <pre className="max-h-96 overflow-auto rounded-xl bg-background/60 p-3 text-xs">
                {logs.join("\n")}
              </pre>
            )}
          </CardContent>
        </Card>
      )}

      {detail && (
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardTitle className="text-base font-medium">Result</CardTitle>
          </CardHeader>
          <CardContent className="px-5">
            <pre className="max-h-96 overflow-auto rounded-xl bg-background/60 p-3 text-xs">
              {detail}
            </pre>
          </CardContent>
        </Card>
      )}
    </div>
  );
}
