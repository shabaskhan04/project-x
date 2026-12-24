"use client";

import { useEffect, useMemo, useRef, useState } from "react";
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
import { direct } from "./control";

// Every Cortex screen reads live gateway data through /api/direct. Nothing is
// invented: unavailable, offline, empty and error states are shown as they are.

type Json = any;

function useLive(token: string, path: string, tick: number, interval = 10000) {
  const [data, setData] = useState<Json>(null);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [rev, setRev] = useState(0);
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
        if (!stopped) setError(String(e).replace(/^Error:\s*/, ""));
      } finally {
        if (!stopped) setLoading(false);
      }
    }
    load();
    const timer = setInterval(load, interval);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [token, path, tick, interval, rev]);
  return { data, error, loading, reload: () => setRev((n) => n + 1) };
}

function State({ error, loading, empty }: { error: string; loading: boolean; empty?: boolean }) {
  if (error) {
    const offline = /offline|unavailable|unreachable|direct mode is off|not configured/i.test(error);
    return (
      <output className="block rounded-xl border border-destructive/30 bg-destructive/10 px-4 py-2 text-sm text-red-200">
        {offline ? "Cortex or the gateway is offline: " : "Request failed: "}
        {error}
      </output>
    );
  }
  if (loading) return <p className="text-sm text-muted-foreground">Loading live data…</p>;
  if (empty) return <p className="text-sm text-muted-foreground">Nothing recorded yet.</p>;
  return null;
}

function Availability({ data }: { data: Json }) {
  if (!data?.availability) return null;
  const variant =
    data.availability === "live" ? "default" : data.availability === "offline" ? "destructive" : "secondary";
  return (
    <Badge variant={variant as "default" | "destructive" | "secondary"}>
      {data.availability}
    </Badge>
  );
}

function JsonBlock({ value }: { value: unknown }) {
  if (value === null || value === undefined) return null;
  return (
    <pre className="max-h-72 overflow-auto rounded-xl border border-border/60 bg-background/60 p-3 text-xs">
      {JSON.stringify(value, null, 2)}
    </pre>
  );
}

export default function Cortex({ token, page }: { token: string; page: string }) {
  if (page === "Knowledge graph") return <GraphExplorer token={token} />;
  if (page === "Agents") return <Agents token={token} />;
  if (page === "Workflows") return <Workflows token={token} />;
  if (page === "Proactive" || page === "Notifications") return <Proactive token={token} />;
  return <CortexOverview token={token} />;
}

function CortexOverview({ token }: { token: string }) {
  const [tick, setTick] = useState(0);
  const { data, error, loading } = useLive(token, "/v1/cortex/status", tick);
  const telemetry = useLive(token, "/v1/telemetry", tick, 15000);
  const [syncNote, setSyncNote] = useState("");
  async function sync() {
    try {
      const r = await direct(token, "/v1/cortex/sync", "POST", {});
      setSyncNote(
        r.availability === "live"
          ? `Sync pushed ${r.data?.pushed ?? 0} record(s); remote cursor ${r.data?.remote_seq ?? "?"}.`
          : `Sync unavailable: ${r.error ?? r.availability}`,
      );
      setTick((n) => n + 1);
    } catch (e) {
      setSyncNote("Sync failed: " + String(e));
    }
  }
  const health = data?.health;
  const caps = data?.capabilities;
  const cortex = data?.cortex ?? {};
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <Availability data={data} />
        {cortex.circuit_open != null && (
          <Badge variant={cortex.circuit_open ? "destructive" : "secondary"}>
            circuit {cortex.circuit_open ? "open" : "closed"}
          </Badge>
        )}
        <Button size="sm" variant="outline" onClick={() => setTick((n) => n + 1)}>
          Refresh
        </Button>
        <Button size="sm" onClick={sync} disabled={data?.availability !== "live"}>
          Sync now
        </Button>
      </div>
      {syncNote && <output className="block text-sm text-muted-foreground">{syncNote}</output>}
      <State error={error || (data?.availability !== "live" ? data?.health_error || data?.error || "" : "")} loading={loading && !data} />
      <div className="grid gap-4 lg:grid-cols-2">
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardTitle className="text-base font-medium">Device B — Cortex peer</CardTitle>
            <CardDescription>mTLS peer health, resources and routing.</CardDescription>
          </CardHeader>
          <CardContent className="space-y-3 px-5 text-sm">
            {cortex.configured === false && (
              <p className="text-muted-foreground">Cortex is not configured on this gateway.</p>
            )}
            <div className="flex flex-wrap gap-2">
              <Badge variant="outline">peer {String(cortex.addr ?? "unset")}</Badge>
              <Badge variant="outline">remote seq {String(health?.sync?.remote_seq ?? cortex.remote_seq ?? "?")}</Badge>
              <Badge variant="outline">nodes {String(health?.nodes ?? "?")}</Badge>
            </div>
            {health ? (
              <JsonBlock value={health} />
            ) : (
              <p className="text-muted-foreground">
                No health packet from Cortex. Health-aware routing falls back to local paths.
              </p>
            )}
            {data?.routing && <JsonBlock value={data.routing} />}
          </CardContent>
        </Card>
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardTitle className="text-base font-medium">Device A — Gateway telemetry</CardTitle>
            <CardDescription>Resources, queue and provider health from the gateway.</CardDescription>
          </CardHeader>
          <CardContent className="space-y-3 px-5 text-sm">
            <State error={telemetry.error} loading={telemetry.loading && !telemetry.data} />
            {telemetry.data ? (
              <JsonBlock value={telemetry.data} />
            ) : (
              <p className="text-muted-foreground">Telemetry is unavailable.</p>
            )}
            {caps?.limits && (
              <>
                <p className="text-xs uppercase tracking-wide text-muted-foreground">Resource limits</p>
                <JsonBlock value={caps.limits} />
              </>
            )}
          </CardContent>
        </Card>
      </div>
    </div>
  );
}

type Entity = {
  id: number;
  name?: string;
  kind?: string;
  summary?: string;
  aliases?: string[];
  privacy?: string;
  confirmation?: string;
  stable_id?: string;
};
type Edge = {
  relationship_id?: number;
  subject_id: number;
  predicate: string;
  object_id?: number | null;
  object_value?: string | null;
  confirmation?: string;
  confidence?: number;
  valid_from?: number;
  valid_until?: number | null;
  source_record_id?: string;
  evidence?: { source_record_id?: string; source_revision?: number }[];
};

function GraphExplorer({ token }: { token: string }) {
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [predicate, setPredicate] = useState("");
  const [from, setFrom] = useState("");
  const [entities, setEntities] = useState<Record<number, Entity>>({});
  const [edges, setEdges] = useState<Record<string, Edge>>({});
  const [selected, setSelected] = useState<Entity | null>(null);
  const [edgeSel, setEdgeSel] = useState<Edge | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [searched, setSearched] = useState(false);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const drag = useRef<{ x: number; y: number; px: number; py: number } | null>(null);

  function merge(nextEntities: Entity[], nextEdges: Edge[], reset = false) {
    setEntities((prev) => {
      const out: Record<number, Entity> = reset ? {} : { ...prev };
      for (const e of nextEntities) if (e?.id) out[e.id] = { ...out[e.id], ...e };
      return out;
    });
    setEdges((prev) => {
      const out: Record<string, Edge> = reset ? {} : { ...prev };
      for (const e of nextEdges) {
        const key = `${e.relationship_id ?? e.subject_id + ":" + e.predicate + ":" + (e.object_id ?? e.object_value)}`;
        out[key] = e;
      }
      return out;
    });
  }

  async function expand(entityId: number, depth = 2, reset = false) {
    try {
      const r = await direct(token, "/v1/cortex/graph", "POST", { entity_id: entityId, depth });
      if (r.availability !== "live") {
        setError(r.error || r.availability);
        return;
      }
      const newEntities: Entity[] = (r.data?.entities ?? []).map((e: Entity) => e);
      // neighbors() returns ids or entities depending on protocol version.
      const ids: number[] = r.data?.entities ?? [];
      const resolved = newEntities.some((e) => e?.id)
        ? newEntities
        : ids.map((id) => ({ id }));
      if (selected == null || reset) {
        const match = resolved.find((e) => e.id === entityId);
        if (match) setSelected(match);
      }
      merge(resolved, r.data?.edges ?? [], reset);
    } catch (e) {
      setError(String(e));
    }
  }

  async function search() {
    if (!query.trim()) return;
    setBusy(true);
    setError("");
    try {
      const r = await direct(token, "/v1/cortex/graph", "POST", {
        query: query.trim(),
        provider: "local",
        cloud_authorized: false,
      });
      if (r.availability !== "live") {
        setError(r.error || r.availability);
        return;
      }
      const found: Entity[] = r.data?.entities ?? [];
      // Progressive loading: first page, then expand each entity's neighbourhood.
      merge(found, [], true);
      setSelected(found[0] ?? null);
      setSearched(true);
      for (const e of found.slice(0, 4)) await expand(e.id, 1, false);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  const entityList = useMemo(() => {
    const minTs = from ? Date.parse(from) / 1000 : 0;
    const visibleIds = new Set<number>();
    const es = Object.values(edges).filter((e) => {
      if (predicate && !e.predicate.toLowerCase().includes(predicate.toLowerCase())) return false;
      if (minTs && (e.valid_from ?? 0) < minTs) return false;
      return true;
    });
    for (const e of es) {
      visibleIds.add(e.subject_id);
      if (e.object_id) visibleIds.add(e.object_id);
    }
    if (!Object.keys(edges).length) for (const e of Object.values(entities)) visibleIds.add(e.id);
    return Object.values(entities)
      .filter((e) => visibleIds.has(e.id))
      .filter((e) => !kind || (e.kind ?? "").toLowerCase().includes(kind.toLowerCase()))
      .filter((e) => !confirmation || (e.confirmation ?? "") === confirmation);
  }, [entities, edges, kind, confirmation, predicate, from]);

  const visibleEdges = useMemo(() => {
    const ids = new Set(entityList.map((e) => e.id));
    return Object.values(edges).filter((e) => {
      if (!ids.has(e.subject_id)) return false;
      if (e.object_id && !ids.has(e.object_id)) return false;
      if (predicate && !e.predicate.toLowerCase().includes(predicate.toLowerCase())) return false;
      if (from && (e.valid_from ?? 0) < Date.parse(from) / 1000) return false;
      return true;
    });
  }, [edges, entityList, predicate, from]);

  // Deterministic radial layout around the selected node; no layout engine.
  const layout = useMemo(() => {
    const map: Record<number, { x: number; y: number }> = {};
    const center = selected?.id;
    const ring = entityList.filter((e) => e.id !== center).slice(0, 40);
    if (center) map[center] = { x: 320, y: 200 };
    ring.forEach((e, i) => {
      const angle = (i / Math.max(ring.length, 1)) * Math.PI * 2;
      const radius = i % 2 === 0 ? 140 : 220;
      map[e.id] = { x: 320 + Math.cos(angle) * radius, y: 200 + Math.sin(angle) * radius };
    });
    if (!center) entityList.slice(0, 41).forEach((e, i) => {
      const angle = (i / Math.max(entityList.length, 1)) * Math.PI * 2;
      map[e.id] = { x: 320 + Math.cos(angle) * 180, y: 200 + Math.sin(angle) * 140 };
    });
    return map;
  }, [entityList, selected]);

  const kinds = Array.from(new Set(Object.values(entities).map((e) => e.kind).filter(Boolean)));

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-end gap-2">
        <div className="min-w-56 flex-1 space-y-1">
          <Label htmlFor="cg-query">Search entities</Label>
          <Input
            id="cg-query"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && search()}
            placeholder="Project Orion, decision, commitment…"
            className="h-10 rounded-xl bg-background/60"
          />
        </div>
        <div className="space-y-1">
          <Label htmlFor="cg-kind">Kind</Label>
          <select id="cg-kind" value={kind} onChange={(e) => setKind(e.target.value)} className="h-10 rounded-xl border border-border bg-background/60 px-3 text-sm">
            <option value="">All</option>
            {kinds.map((k) => <option key={k} value={k!}>{k}</option>)}
          </select>
        </div>
        <div className="space-y-1">
          <Label htmlFor="cg-conf">Confirmation</Label>
          <select id="cg-conf" value={confirmation} onChange={(e) => setConfirmation(e.target.value)} className="h-10 rounded-xl border border-border bg-background/60 px-3 text-sm">
            <option value="">Any</option>
            <option value="confirmed">Confirmed</option>
            <option value="inferred">Inferred</option>
            <option value="uncertain">Uncertain</option>
          </select>
        </div>
        <div className="space-y-1">
          <Label htmlFor="cg-pred">Relationship</Label>
          <Input id="cg-pred" value={predicate} onChange={(e) => setPredicate(e.target.value)} placeholder="works_on" className="h-10 w-36 rounded-xl bg-background/60" />
        </div>
        <div className="space-y-1">
          <Label htmlFor="cg-from">Valid from</Label>
          <Input id="cg-from" type="date" value={from} onChange={(e) => setFrom(e.target.value)} className="h-10 rounded-xl bg-background/60" />
        </div>
        <Button onClick={search} disabled={busy || !query.trim()}>{busy ? "Loading…" : "Search"}</Button>
      </div>
      <State error={error} loading={false} empty={searched && !entityList.length && !error} />
      <div className="grid gap-4 lg:grid-cols-[1fr_320px]">
        <Card className="rounded-2xl border-border/70 bg-card/80 py-4 shadow-none">
          <CardHeader className="flex flex-row items-center justify-between gap-2 px-4 pb-2">
            <CardDescription>Drag to pan, wheel to zoom, click a node to expand its neighbourhood.</CardDescription>
            <div className="flex gap-1">
              <Button size="sm" variant="outline" onClick={() => setZoom((z) => Math.min(2.5, z + 0.2))}>+</Button>
              <Button size="sm" variant="outline" onClick={() => setZoom((z) => Math.max(0.4, z - 0.2))}>−</Button>
              <Button size="sm" variant="outline" onClick={() => { setZoom(1); setPan({ x: 0, y: 0 }); }}>Reset</Button>
            </div>
          </CardHeader>
          <CardContent className="px-4">
            {!entityList.length ? (
              <p className="py-10 text-center text-sm text-muted-foreground">
                Search or expand an entity to load the graph. Only authorized data is returned.
              </p>
            ) : (
              <svg
                viewBox="0 0 640 400"
                className="h-[420px] w-full touch-none rounded-xl border border-border/60 bg-background/50"
                onWheel={(e) => {
                  e.preventDefault();
                  setZoom((z) => Math.min(2.5, Math.max(0.4, z - e.deltaY * 0.001)));
                }}
                onPointerDown={(e) => {
                  drag.current = { x: e.clientX, y: e.clientY, px: pan.x, py: pan.y };
                  (e.target as Element).setPointerCapture?.(e.pointerId);
                }}
                onPointerMove={(e) => {
                  if (!drag.current) return;
                  setPan({ x: drag.current.px + (e.clientX - drag.current.x), y: drag.current.py + (e.clientY - drag.current.y) });
                }}
                onPointerUp={() => { drag.current = null; }}
              >
                <g transform={`translate(${pan.x} ${pan.y}) scale(${zoom})`}>
                  {visibleEdges.map((e, i) => {
                    const a = layout[e.subject_id];
                    const b = e.object_id ? layout[e.object_id] : undefined;
                    if (!a) return null;
                    const x2 = b?.x ?? a.x + 60;
                    const y2 = b?.y ?? a.y + 60;
                    return (
                      <g key={i}>
                        <line x1={a.x} y1={a.y} x2={x2} y2={y2} stroke="currentColor" strokeOpacity={edgeSel === e ? 0.9 : 0.3} strokeWidth={edgeSel === e ? 1.6 : 1} />
                        <text
                          x={(a.x + x2) / 2}
                          y={(a.y + y2) / 2}
                          fontSize="8"
                          fill="currentColor"
                          fillOpacity="0.7"
                          className="cursor-pointer select-none"
                          onClick={() => setEdgeSel(e)}
                        >
                          {e.predicate}
                        </text>
                      </g>
                    );
                  })}
                  {entityList.map((e) => {
                    const p = layout[e.id];
                    if (!p) return null;
                    const active = selected?.id === e.id;
                    return (
                      <g
                        key={e.id}
                        transform={`translate(${p.x} ${p.y})`}
                        className="cursor-pointer"
                        onClick={() => { setSelected(e); expand(e.id, 2, false); }}
                      >
                        <circle r={active ? 10 : 7} fill={active ? "hsl(var(--primary))" : "hsl(var(--muted-foreground))"} fillOpacity={active ? 1 : 0.55} />
                        <text x="12" y="3" fontSize="10" fill="currentColor" className="select-none">
                          {(e.name ?? `#${e.id}`).slice(0, 22)}
                        </text>
                      </g>
                    );
                  })}
                </g>
              </svg>
            )}
          </CardContent>
        </Card>
        <div className="space-y-4">
          <Card className="rounded-2xl border-border/70 bg-card/80 py-4 shadow-none">
            <CardHeader className="px-4">
              <CardTitle className="text-base font-medium">Entity details</CardTitle>
            </CardHeader>
            <CardContent className="space-y-2 px-4 text-sm">
              {!selected && <p className="text-muted-foreground">Select a node to inspect it.</p>}
              {selected && (
                <>
                  <div className="flex flex-wrap gap-1">
                    <Badge variant="outline">{selected.kind ?? "entity"}</Badge>
                    {selected.confirmation && <Badge variant="secondary">{selected.confirmation}</Badge>}
                    {selected.privacy && <Badge variant="outline">{selected.privacy}</Badge>}
                  </div>
                  <p className="font-medium">{selected.name ?? `#${selected.id}`}</p>
                  {selected.stable_id && <p className="text-xs text-muted-foreground">{selected.stable_id}</p>}
                  {selected.summary && <p className="text-muted-foreground">{selected.summary}</p>}
                  <Button size="sm" variant="outline" onClick={() => expand(selected.id, 3, false)}>
                    Expand neighbourhood (depth 3)
                  </Button>
                </>
              )}
            </CardContent>
          </Card>
          <Card className="rounded-2xl border-border/70 bg-card/80 py-4 shadow-none">
            <CardHeader className="px-4">
              <CardTitle className="text-base font-medium">Relationship evidence</CardTitle>
              <CardDescription>Click a relationship label to view its sources.</CardDescription>
            </CardHeader>
            <CardContent className="space-y-2 px-4 text-sm">
              {!edgeSel && <p className="text-muted-foreground">No relationship selected.</p>}
              {edgeSel && (
                <>
                  <p className="font-medium">
                    {entities[edgeSel.subject_id]?.name ?? `#${edgeSel.subject_id}`} — {edgeSel.predicate} —{" "}
                    {edgeSel.object_id
                      ? entities[edgeSel.object_id]?.name ?? `#${edgeSel.object_id}`
                      : edgeSel.object_value ?? "value"}
                  </p>
                  <div className="flex flex-wrap gap-1">
                    {edgeSel.confirmation && <Badge variant="secondary">{edgeSel.confirmation}</Badge>}
                    {edgeSel.confidence != null && <Badge variant="outline">confidence {edgeSel.confidence}</Badge>}
                    {edgeSel.valid_until && <Badge variant="outline">until {new Date(edgeSel.valid_until * 1000).toLocaleDateString()}</Badge>}
                  </div>
                  {edgeSel.source_record_id && <p className="text-xs text-muted-foreground">record {edgeSel.source_record_id}</p>}
                  <JsonBlock value={edgeSel.evidence ?? []} />
                </>
              )}
            </CardContent>
          </Card>
        </div>
      </div>
    </div>
  );
}

function Agents({ token }: { token: string }) {
  const [tick, setTick] = useState(0);
  const agents = useLive(token, "/v1/cortex/agents", tick, 15000);
  const runs = useLive(token, "/v1/cortex/runs", tick, 5000);
  const [agentId, setAgentId] = useState("");
  const [task, setTask] = useState("");
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<Json>(null);
  async function run() {
    if (!agentId || !task.trim()) return;
    setBusy(true);
    setNote("");
    setResult(null);
    try {
      const r = await direct(token, "/v1/cortex/agent/run", "POST", { agent_id: agentId, task: task.trim() });
      setResult(r);
      setNote(r.availability === "live" ? `Executed on ${r.node} (${r.data?.status ?? "done"}).` : `Unavailable: ${r.error ?? r.availability}`);
      setTick((n) => n + 1);
    } catch (e) {
      setNote("Run failed: " + String(e));
    } finally {
      setBusy(false);
    }
  }
  const list: Json[] = agents.data?.agents ?? [];
  return (
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        Agent registry from Cortex capabilities. Execution uses Device B tools through mTLS,
        then falls back to the local host with Device A providers. External tools are never auto-approved.
      </p>
      <State error={agents.error} loading={agents.loading && !agents.data} empty={!list.length} />
      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
        {list.map((a) => (
          <Card key={a.id ?? a.name} className="rounded-2xl border-border/70 bg-card/80 py-4 shadow-none">
            <CardHeader className="px-4 pb-2">
              <CardTitle className="flex items-center justify-between gap-2 text-sm font-medium">
                <span>{a.name ?? a.id}</span>
                <Badge variant="outline">{a.id}</Badge>
              </CardTitle>
              <CardDescription>{a.description ?? a.purpose ?? "Registered agent"}</CardDescription>
            </CardHeader>
            <CardContent className="space-y-2 px-4 text-xs text-muted-foreground">
              <div className="flex flex-wrap gap-1">
                {(a.allowed_tools ?? a.tools ?? []).slice(0, 6).map((t: string) => (
                  <Badge key={t} variant="secondary">{t}</Badge>
                ))}
              </div>
              <div className="flex flex-wrap gap-1">
                <Badge variant="outline">cloud {String(a.cloud_allowed ?? a.allow_cloud ?? false)}</Badge>
                {a.model_role && <Badge variant="outline">role {a.model_role}</Badge>}
              </div>
              <Button size="sm" variant="outline" onClick={() => setAgentId(a.id)}>Select for run</Button>
            </CardContent>
          </Card>
        ))}
      </div>
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">Run an agent</CardTitle>
          <CardDescription>{agentId ? `Selected: ${agentId}` : "Select or enter an agent id."}</CardDescription>
        </CardHeader>
        <CardContent className="space-y-3 px-5">
          <div className="grid gap-3 md:grid-cols-[220px_1fr]">
            <div className="space-y-1">
              <Label htmlFor="agent-id">Agent id</Label>
              <Input id="agent-id" value={agentId} onChange={(e) => setAgentId(e.target.value)} className="h-10 rounded-xl bg-background/60" />
            </div>
            <div className="space-y-1">
              <Label htmlFor="agent-task">Task</Label>
              <Textarea id="agent-task" value={task} onChange={(e) => setTask(e.target.value)} rows={3} placeholder="What should the agent do?" />
            </div>
          </div>
          <Button onClick={run} disabled={busy || !agentId || !task.trim()}>{busy ? "Running…" : "Run agent"}</Button>
          {note && <output className="block rounded-xl border border-primary/25 bg-primary/10 px-4 py-2 text-sm">{note}</output>}
          {result && <JsonBlock value={result} />}
        </CardContent>
      </Card>
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="flex flex-row items-center justify-between px-5">
          <div>
            <CardTitle className="text-base font-medium">Execution timeline</CardTitle>
            <CardDescription>Latest agent runs recorded on Cortex.</CardDescription>
          </div>
          <Button size="sm" variant="outline" onClick={() => setTick((n) => n + 1)}>Refresh</Button>
        </CardHeader>
        <CardContent className="space-y-2 px-5">
          <State error={runs.error} loading={runs.loading && !runs.data} empty={!runs.data?.data?.runs?.length} />
          {(runs.data?.data?.runs ?? []).map((r: Json) => (
            <details key={r.execution_id} className="rounded-xl border border-border/60 bg-background/40 p-3 text-sm">
              <summary className="flex cursor-pointer flex-wrap items-center gap-2">
                <Badge variant={r.status === "failed" ? "destructive" : "secondary"}>{r.status}</Badge>
                <span>{r.agent_id}</span>
                <span className="text-xs text-muted-foreground">{r.execution_id}</span>
              </summary>
              <div className="mt-2 space-y-2">
                <JsonBlock value={r.execution} />
                {(r.status === "running" || r.status === "queued") && (
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={async () => {
                      await direct(token, "/v1/cortex/agent/cancel", "POST", { execution_id: r.execution_id });
                      setTick((n) => n + 1);
                    }}
                  >
                    Cancel
                  </Button>
                )}
              </div>
            </details>
          ))}
        </CardContent>
      </Card>
    </div>
  );
}

const WORKFLOW_TEMPLATE = JSON.stringify(
  {
    id: "owner_check",
    name: "Owner check",
    version: 1,
    description: "Example workflow: query memory, notify the owner.",
    trigger: { kind: "manual" },
    steps: [
      { id: "collect", type: "memory_query", query: "unfinished commitments" },
      { id: "tell", type: "notify", template: "Owner check finished" },
    ],
  },
  null,
  2,
);

function Workflows({ token }: { token: string }) {
  const [tick, setTick] = useState(0);
  const wf = useLive(token, "/v1/cortex/workflows", tick, 20000);
  const runs = useLive(token, "/v1/cortex/workflow-runs", tick, 8000);
  const [definition, setDefinition] = useState(WORKFLOW_TEMPLATE);
  const [input, setInput] = useState("");
  const [note, setNote] = useState("");
  const [reply, setReply] = useState<Json>(null);
  const [busy, setBusy] = useState(false);
  async function post(path: string, body: Json, ok: string) {
    setBusy(true);
    setNote("");
    setReply(null);
    try {
      const r = await direct(token, path, "POST", body);
      setReply(r);
      setNote(r.availability === "live" ? ok : `Unavailable: ${r.error ?? r.availability}`);
      setTick((n) => n + 1);
    } catch (e) {
      setNote("Request failed: " + String(e));
    } finally {
      setBusy(false);
    }
  }
  async function validateAndSave() {
    let parsed: Json;
    try {
      parsed = JSON.parse(definition);
    } catch (e) {
      setNote("Invalid JSON: " + String(e));
      return;
    }
    setNote("");
    try {
      const r = await direct(token, "/v1/cortex/workflows/save", "POST", { definition: parsed });
      if (r.availability === "live") {
        setNote(`Saved ${r.data?.saved} (${r.data?.steps} steps).`);
        setTick((n) => n + 1);
      } else {
        setNote(`Not saved: ${r.error ?? r.availability}`);
      }
    } catch (e) {
      setNote("Save failed: " + String(e));
    }
  }
  const list: Json[] = wf.data?.workflows ?? [];
  return (
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        Workflows run on Device B. The builder below edits the typed workflow definition (triggers,
        agent steps, conditions, actions and connections), validates it on Cortex, dry-runs it
        without side effects, then saves it for scheduled or manual execution.
      </p>
      <State error={wf.error} loading={wf.loading && !wf.data} empty={!list.length} />
      <div className="space-y-2">
        {list.map((w) => (
          <details key={w.id} className="rounded-2xl border border-border/70 bg-card/80 p-4 text-sm">
            <summary className="flex cursor-pointer flex-wrap items-center gap-2">
              <Badge variant={w.enabled ? "default" : "secondary"}>{w.enabled ? "enabled" : "disabled"}</Badge>
              <span className="font-medium">{w.id}</span>
              <span className="text-xs text-muted-foreground">v{w.version}</span>
              <span className="ml-auto flex gap-1">
                <Button size="sm" variant="outline" onClick={() => post("/v1/cortex/workflows/run", { workflow_id: w.id, dry_run: true }, "Dry run validated; nothing executed.")}>
                  Dry run
                </Button>
                <Button size="sm" onClick={() => post("/v1/cortex/workflows/run", { workflow_id: w.id, input }, "Workflow executed.")}>
                  Run
                </Button>
              </span>
            </summary>
            <div className="mt-3 space-y-2">
              <Textarea rows={8} readOnly value={String(w.definition ?? "")} className="font-mono text-xs" />
              <Button
                size="sm"
                variant="outline"
                onClick={() => setDefinition(String(w.definition ?? WORKFLOW_TEMPLATE))}
              >
                Load into editor
              </Button>
            </div>
          </details>
        ))}
      </div>
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">Workflow builder</CardTitle>
          <CardDescription>
            Trigger kinds: manual, schedule (every_seconds or at_hour_utc), event. Step types include
            memory_query, graph_query, agent, condition, tool, mcp_call, notify, approval, transform.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-3 px-5">
          <div className="space-y-1">
            <Label htmlFor="wf-input">Input (optional, passed to steps)</Label>
            <Input id="wf-input" value={input} onChange={(e) => setInput(e.target.value)} className="h-10 rounded-xl bg-background/60" />
          </div>
          <div className="space-y-1">
            <Label htmlFor="wf-def">Definition (JSON)</Label>
            <Textarea id="wf-def" value={definition} onChange={(e) => setDefinition(e.target.value)} rows={16} className="font-mono text-xs" spellCheck={false} />
          </div>
          <div className="flex flex-wrap gap-2">
            <Button variant="outline" onClick={() => setDefinition(WORKFLOW_TEMPLATE)}>Reset template</Button>
            <Button variant="outline" disabled={busy} onClick={validateAndSave}>Validate and save</Button>
            <Button
              disabled={busy}
              onClick={() => {
                try {
                  const parsed = JSON.parse(definition);
                  setDefinition(JSON.stringify(parsed, null, 2));
                  post("/v1/cortex/workflows/save", { definition: parsed }, "Saved.").then(() =>
                    post("/v1/cortex/workflows/run", { workflow_id: parsed.id, dry_run: true }, "Saved and dry-run validated."),
                  );
                } catch (e) {
                  setNote("Invalid JSON: " + String(e));
                }
              }}
            >
              Save and dry-run
            </Button>
          </div>
          {note && <output className="block rounded-xl border border-primary/25 bg-primary/10 px-4 py-2 text-sm">{note}</output>}
          {reply && <JsonBlock value={reply} />}
        </CardContent>
      </Card>
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="flex flex-row items-center justify-between px-5">
          <div>
            <CardTitle className="text-base font-medium">Workflow execution history</CardTitle>
            <CardDescription>Approval steps pause until the owner approves here.</CardDescription>
          </div>
          <Button size="sm" variant="outline" onClick={() => setTick((n) => n + 1)}>Refresh</Button>
        </CardHeader>
        <CardContent className="space-y-2 px-5">
          <State error={runs.error} loading={runs.loading && !runs.data} empty={!runs.data?.data?.runs?.length} />
          {(runs.data?.data?.runs ?? []).map((r: Json) => (
            <details key={r.id} className="rounded-xl border border-border/60 bg-background/40 p-3 text-sm">
              <summary className="flex cursor-pointer flex-wrap items-center gap-2">
                <Badge variant={r.status === "failed" ? "destructive" : r.status === "waiting_approval" ? "secondary" : "outline"}>
                  {r.status}
                </Badge>
                <span>{r.workflow_id}</span>
                <span className="text-xs text-muted-foreground">{r.id}</span>
              </summary>
              <div className="mt-2 space-y-2">
                <JsonBlock value={r} />
                {r.status === "waiting_approval" && (
                  <div className="flex gap-2">
                    <Button size="sm" onClick={() => post("/v1/cortex/workflows/run", { run_id: r.id, approve: true }, "Approved and resumed.")}>Approve</Button>
                    <Button size="sm" variant="outline" onClick={() => post("/v1/cortex/workflows/run", { run_id: r.id, approve: false }, "Rejected.")}>Reject</Button>
                  </div>
                )}
              </div>
            </details>
          ))}
        </CardContent>
      </Card>
    </div>
  );
}

function Proactive({ token }: { token: string }) {
  const [tick, setTick] = useState(0);
  const live = useLive(token, "/v1/cortex/proactive", tick, 20000);
  const inbox = useLive(token, "/v1/notifications", tick, 15000);
  const [ackNote, setAckNote] = useState("");
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState<Json | null>(null);
  const s = form ?? live.data?.data?.settings ?? {};
  useEffect(() => {
    if (live.data?.data?.settings) setForm(live.data.data.settings);
  }, [live.data]);
  async function save(extra: Json = {}) {
    setBusy(true);
    setNote("");
    try {
      const r = await direct(token, "/v1/cortex/proactive", "POST", {
        enabled: !!s.enabled,
        quiet_start_utc: Number(s.quiet_start_utc ?? 22),
        quiet_end_utc: Number(s.quiet_end_utc ?? 7),
        max_per_day: Number(s.max_per_day ?? 3),
        duplicate_days: Number(s.duplicate_days ?? 7),
        categories: s.categories ?? {},
        ...extra,
      });
      if (r.availability === "live") {
        setNote(
          extra.tick
            ? `Evaluated: ${(r.data?.suggestions ?? []).length} suggestion(s).`
            : "Saved proactive settings.",
        );
        setForm(r.data?.settings ?? s);
        setTick((n) => n + 1);
      } else {
        setNote(`Unavailable: ${r.error ?? r.availability}`);
      }
    } catch (e) {
      setNote("Request failed: " + String(e));
    } finally {
      setBusy(false);
    }
  }
  const categories: Record<string, boolean> = s.categories ?? {};
  const history: Json[] = live.data?.data?.history ?? [];
  const suggestions: Json[] = live.data?.data?.suggestions ?? [];
  return (
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        Proactive rules run on Device B during the gateway's scheduled tick. Quiet hours are UTC
        hours; duplicate suppression, daily limits and snooze are enforced by Cortex before notify.
      </p>
      <State error={live.error} loading={live.loading && !live.data} />
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">Proactive assistance</CardTitle>
          <CardDescription>Pause, resume and bound background notifications.</CardDescription>
        </CardHeader>
        <CardContent className="space-y-4 px-5">
          <div className="flex flex-wrap items-center gap-3">
            <Button size="sm" variant={s.enabled ? "default" : "outline"} disabled={busy} onClick={() => { const next = { ...s, enabled: true }; setForm(next); save({ enabled: true }); }}>
              {s.enabled ? "Enabled" : "Enable"}
            </Button>
            <Button size="sm" variant="outline" disabled={busy} onClick={() => { const next = { ...s, enabled: false }; setForm(next); save({ enabled: false }); }}>
              Pause
            </Button>
            <Button size="sm" disabled={busy} onClick={() => save({ tick: true })}>Evaluate now</Button>
            <Badge variant="outline">snooze until {s.snooze_until ? new Date(s.snooze_until * 1000).toLocaleString() : "—"}</Badge>
          </div>
          <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
            <div className="space-y-1">
              <Label htmlFor="p-qs">Quiet start (UTC hour)</Label>
              <Input id="p-qs" type="number" min={0} max={23} value={s.quiet_start_utc ?? 22} onChange={(e) => setForm({ ...s, quiet_start_utc: Number(e.target.value) })} className="h-10 rounded-xl bg-background/60" />
            </div>
            <div className="space-y-1">
              <Label htmlFor="p-qe">Quiet end (UTC hour)</Label>
              <Input id="p-qe" type="number" min={0} max={23} value={s.quiet_end_utc ?? 7} onChange={(e) => setForm({ ...s, quiet_end_utc: Number(e.target.value) })} className="h-10 rounded-xl bg-background/60" />
            </div>
            <div className="space-y-1">
              <Label htmlFor="p-max">Max per day</Label>
              <Input id="p-max" type="number" min={0} max={24} value={s.max_per_day ?? 3} onChange={(e) => setForm({ ...s, max_per_day: Number(e.target.value) })} className="h-10 rounded-xl bg-background/60" />
            </div>
            <div className="space-y-1">
              <Label htmlFor="p-dup">Duplicate suppression (days)</Label>
              <Input id="p-dup" type="number" min={1} max={90} value={s.duplicate_days ?? 7} onChange={(e) => setForm({ ...s, duplicate_days: Number(e.target.value) })} className="h-10 rounded-xl bg-background/60" />
            </div>
          </div>
          {Object.keys(categories).length > 0 && (
            <div className="flex flex-wrap gap-2">
              {Object.entries(categories).map(([name, on]) => (
                <Button
                  key={name}
                  size="sm"
                  variant={on ? "default" : "outline"}
                  onClick={() => {
                    const next = { ...s, categories: { ...categories, [name]: !on } };
                    setForm(next);
                    save({ categories: { [name]: !on } });
                  }}
                >
                  {name}: {on ? "on" : "off"}
                </Button>
              ))}
            </div>
          )}
          <div className="flex flex-wrap gap-2">
            <Button disabled={busy} onClick={() => save()}>Save settings</Button>
            <Button variant="outline" disabled={busy} onClick={() => save({ snooze_until: Math.floor(Date.now() / 1000) + 86400 })}>Snooze 24h</Button>
            <Button variant="outline" disabled={busy} onClick={() => save({ snooze_until: 1 })}>Clear snooze</Button>
          </div>
          {note && <output className="block rounded-xl border border-primary/25 bg-primary/10 px-4 py-2 text-sm">{note}</output>}
        </CardContent>
      </Card>
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">Suggestions and history</CardTitle>
        </CardHeader>
        <CardContent className="space-y-2 px-5 text-sm">
          <State error={live.error} loading={live.loading && !live.data} empty={!suggestions.length && !history.length} />
          {suggestions.map((sg, i) => (
            <div key={i} className="rounded-xl border border-primary/25 bg-primary/10 p-3">{sg.text ?? JSON.stringify(sg)}</div>
          ))}
          {history.map((h, i) => (
            <details key={h.id ?? i} className="rounded-xl border border-border/60 bg-background/40 p-3">
              <summary className="cursor-pointer">{h.text ?? JSON.stringify(h)}</summary>
              <JsonBlock value={h} />
            </details>
          ))}
        </CardContent>
      </Card>
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">Notification inbox</CardTitle>
          <CardDescription>
            Delivered suggestions and workflow notices recorded on this device. The Android client reads the same inbox; acknowledging clears it here and there.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-2 px-5 text-sm">
          <div className="flex flex-wrap items-center gap-2">
            <Button
              size="sm"
              variant="outline"
              onClick={async () => {
                try {
                  const r = await direct(token, "/v1/notifications/ack", "POST", { all: true });
                  setAckNote(`Acknowledged ${r.acknowledged ?? 0} notification(s).`);
                  inbox.reload();
                } catch (e) {
                  setAckNote("Acknowledge failed: " + String(e));
                }
              }}
            >
              Acknowledge all
            </Button>
            <Button size="sm" variant="outline" onClick={inbox.reload}>Refresh</Button>
            {ackNote && <span className="text-xs text-muted-foreground">{ackNote}</span>}
          </div>
          <State error={inbox.error} loading={inbox.loading && !inbox.data} empty={!(inbox.data?.notifications ?? []).length} />
          {(inbox.data?.notifications ?? []).map((n: Json) => (
            <div key={String(n.id)} className={`rounded-xl border p-3 ${n.acknowledged_at ? "border-border/50 bg-background/30 opacity-70" : "border-primary/25 bg-primary/10"}`}>
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span>
                  <Badge variant="outline" className="mr-2">{String(n.category ?? "general")}</Badge>
                  {String(n.text ?? "")}
                </span>
                <div className="flex items-center gap-2">
                  <span className="text-xs text-muted-foreground">
                    {n.telegram ? "Telegram queued" : "Inbox only"} · {new Date(Number(n.created_at ?? 0) * 1000).toLocaleString()}
                  </span>
                  {!n.acknowledged_at && (
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={async () => {
                        await direct(token, "/v1/notifications/ack", "POST", { id: n.id });
                        inbox.reload();
                      }}
                    >
                      Acknowledge
                    </Button>
                  )}
                </div>
              </div>
            </div>
          ))}
        </CardContent>
      </Card>
    </div>
  );
}
