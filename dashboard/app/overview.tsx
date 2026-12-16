"use client";

import { useEffect, useState } from "react";
import {
  Activity,
  CheckCircle2,
  CircleGauge,
  Clock,
  Cloud,
  Radio,
  Server,
  Users,
} from "lucide-react";
import {
  Area,
  AreaChart,
  CartesianGrid,
  PolarAngleAxis,
  RadialBar,
  RadialBarChart,
  XAxis,
} from "recharts";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  ChartContainer,
  ChartTooltip,
  ChartTooltipContent,
  type ChartConfig,
} from "@/components/ui/chart";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";

// Overview reads live gateway data through the Next.js proxy route. When the
// dashboard is hosted on Vercel, that route calls the phone gateway through
// JARVIS_GATEWAY_URL. Nothing here invents data: empty states stay empty.

type Task = {
  id: number;
  title: string;
  status: string;
  kind: string;
  updated_at: number;
  result?: string | null;
  approvals?: number;
};
type Worker = {
  id: number;
  name: string;
  status: string;
  last_seen: number;
  lease_task: number | null;
};
type Provider = {
  name: string;
  kind?: string;
  model?: string;
  enabled?: boolean;
};
type Status = {
  status?: string;
  models?: string;
  zone?: string;
  routing_mode?: string;
  provider_health?: { provider?: string; state?: string } | null;
};
type HistoryItem = { id: string; kind: string; text: string; result?: string };

const activityConfig = {
  tasks: { label: "Tasks touched", color: "var(--chart-1)" },
} satisfies ChartConfig;

const gaugeConfig = {
  value: { label: "Completed", color: "var(--chart-1)" },
} satisfies ChartConfig;

function toMs(value: number) {
  if (!Number.isFinite(value) || value <= 0) return 0;
  return value > 1e12 ? value : value * 1000;
}

function statusVariant(status: string) {
  if (status === "done") return "default" as const;
  if (status === "waiting_approval" || status === "queued") return "secondary" as const;
  if (status === "failed" || status === "unknown") return "destructive" as const;
  return "outline" as const;
}

export default function Overview({
  token,
  report,
  stamp,
  heartbeat,
  history,
  offline,
  onNavigate,
}: {
  token: string;
  report: Record<string, string[]>;
  stamp: string;
  heartbeat: string;
  history: HistoryItem[];
  offline: boolean;
  onNavigate: (page: string) => void;
}) {
  const [status, setStatus] = useState<Status | null>(null);
  const [tasks, setTasks] = useState<Task[]>([]);
  const [workers, setWorkers] = useState<Worker[]>([]);
  const [providers, setProviders] = useState<Provider[]>([]);
  const [note, tell] = useState("");

  useEffect(() => {
    let stopped = false;
    async function get(path: string) {
      const response = await fetch("/api/direct?path=" + encodeURIComponent(path), {
        headers: { Authorization: "Bearer " + token },
        cache: "no-store",
        signal: AbortSignal.timeout(15000),
      });
      if (response.status === 503) throw Error("direct mode is off");
      if (!response.ok) throw Error("gateway unreachable");
      return response.json();
    }
    async function load() {
      try {
        const [s, t, w, p] = await Promise.all([
          get("/v1/status"),
          get("/v1/tasks"),
          get("/v1/workers"),
          get("/v1/providers"),
        ]);
        if (stopped) return;
        setStatus(s ?? null);
        setTasks(Array.isArray(t?.items) ? t.items : []);
        setWorkers(Array.isArray(w?.items) ? w.items : []);
        setProviders(Array.isArray(p?.items) ? p.items : []);
        tell("");
      } catch (error) {
        if (!stopped) tell(String(error instanceof Error ? error.message : error));
      }
    }
    load();
    const timer = setInterval(load, 5000);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [token]);

  const ready = status?.status === "ready";
  const total = tasks.length;
  const done = tasks.filter((t) => t.status === "done").length;
  const waiting = tasks.filter((t) => t.status === "waiting_approval").length;
  const open = tasks.filter((t) =>
    ["queued", "running", "waiting_approval"].includes(t.status),
  ).length;
  const completion = total ? Math.round((done / total) * 100) : null;
  const activeProviders = providers.filter((p) => p.enabled).length;
  const onlineWorkers = workers.filter((w) => w.status !== "offline").length;
  const health = status?.provider_health;

  const now = new Date();
  const activity = Array.from({ length: 7 }, (_, index) => {
    const day = new Date(now);
    day.setHours(0, 0, 0, 0);
    day.setDate(day.getDate() - (6 - index));
    const next = new Date(day);
    next.setDate(next.getDate() + 1);
    const count = tasks.filter((t) => {
      const ms = toMs(Number(t.updated_at));
      return ms >= day.getTime() && ms < next.getTime();
    }).length;
    return {
      day: day.toLocaleDateString(undefined, { weekday: "short" }),
      tasks: count,
    };
  });
  const activityTotal = activity.reduce((sum, item) => sum + item.tasks, 0);

  const recent = [...tasks]
    .sort((a, b) => toMs(Number(b.updated_at)) - toMs(Number(a.updated_at)))
    .slice(0, 5);

  const gaugeData = [{ name: "complete", value: completion ?? 0 }];
  const reportGroups = ["Health", "Queues", "Errors"];

  return (
    <div className="space-y-4">
      {(note || offline) && (
        <output className="block rounded-xl border border-amber-400/25 bg-amber-400/10 px-4 py-3 text-sm text-amber-200">
          {offline && !note ? "Refresh failed. Displayed data may be stale." : note}
        </output>
      )}

      <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="flex flex-row items-center justify-between gap-2 px-5">
            <CardDescription className="text-[0.68rem] font-medium uppercase tracking-[0.18em]">
              Gateway
            </CardDescription>
            <span className="flex size-8 items-center justify-center rounded-full bg-white/5 text-primary">
              <Radio className="size-4" aria-hidden="true" />
            </span>
          </CardHeader>
          <CardContent className="px-5">
            <div className="flex items-center gap-2">
              <span className="text-3xl font-medium tracking-tight">
                {status ? (ready ? "Ready" : status.status ?? "Unknown") : "…"}
              </span>
              <Badge variant={ready ? "default" : status ? "outline" : "secondary"}>
                {ready ? "live" : status ? "check" : "waiting"}
              </Badge>
            </div>
            <p className="mt-2 text-sm text-muted-foreground">
              Direct mode · {status?.models ?? "offline"} · {status?.zone ?? "—"}
            </p>
          </CardContent>
        </Card>

        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="flex flex-row items-center justify-between gap-2 px-5">
            <CardDescription className="text-[0.68rem] font-medium uppercase tracking-[0.18em]">
              Tasks
            </CardDescription>
            <span className="flex size-8 items-center justify-center rounded-full bg-white/5 text-primary">
              <CheckCircle2 className="size-4" aria-hidden="true" />
            </span>
          </CardHeader>
          <CardContent className="px-5">
            <div className="text-3xl font-medium tracking-tight">{total}</div>
            <p className="mt-2 text-sm text-muted-foreground">
              {waiting} waiting approval · {open} open
            </p>
          </CardContent>
        </Card>

        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="flex flex-row items-center justify-between gap-2 px-5">
            <CardDescription className="text-[0.68rem] font-medium uppercase tracking-[0.18em]">
              Cloud &amp; workers
            </CardDescription>
            <span className="flex size-8 items-center justify-center rounded-full bg-white/5 text-primary">
              <Cloud className="size-4" aria-hidden="true" />
            </span>
          </CardHeader>
          <CardContent className="px-5">
            <div className="flex items-baseline gap-2">
              <span className="text-3xl font-medium tracking-tight">
                {activeProviders}
              </span>
              <span className="text-sm text-muted-foreground">
                providers on · {onlineWorkers} workers
              </span>
            </div>
            <p className="mt-2 truncate text-sm text-muted-foreground">
              {health
                ? `${health.provider ?? "provider"}: ${health.state ?? "unknown"}`
                : "No cloud call yet"}
            </p>
          </CardContent>
        </Card>

        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="flex flex-row items-center justify-between gap-2 px-5">
            <CardDescription className="text-[0.68rem] font-medium uppercase tracking-[0.18em]">
              Routing
            </CardDescription>
            <span className="flex size-8 items-center justify-center rounded-full bg-white/5 text-primary">
              <Clock className="size-4" aria-hidden="true" />
            </span>
          </CardHeader>
          <CardContent className="px-5">
            <div className="text-3xl font-medium tracking-tight">
              {status?.routing_mode ?? "—"}
            </div>
            <p className="mt-2 text-sm text-muted-foreground">
              Last heartbeat {heartbeat || "unknown"}
            </p>
          </CardContent>
        </Card>
      </div>

      <div className="grid gap-4 xl:grid-cols-[minmax(0,1.6fr)_minmax(0,1fr)]">
        <div className="space-y-4">
          <Card className="rounded-3xl border-border/70 bg-card/80 py-5 shadow-none">
            <CardHeader className="px-5">
              <div className="flex items-start justify-between gap-3">
                <div>
                  <CardTitle className="flex items-center gap-2 text-base font-medium">
                    <Activity className="size-4 text-primary" aria-hidden="true" />
                    Task activity
                  </CardTitle>
                  <CardDescription className="mt-1">
                    Tasks touched in the last 7 days · {activityTotal} total
                  </CardDescription>
                </div>
              </div>
            </CardHeader>
            <CardContent className="px-5">
              {total === 0 ? (
                <div className="flex h-[200px] items-center justify-center rounded-2xl border border-dashed border-border/70 text-sm text-muted-foreground">
                  No tasks yet. Chat with X to see activity.
                </div>
              ) : (
                <ChartContainer
                  config={activityConfig}
                  className="h-[200px] w-full"
                >
                  <AreaChart
                    data={activity}
                    margin={{ left: 0, right: 8, top: 8, bottom: 0 }}
                  >
                    <defs>
                      <linearGradient id="fillTasks" x1="0" y1="0" x2="0" y2="1">
                        <stop
                          offset="5%"
                          stopColor="var(--color-tasks)"
                          stopOpacity={0.45}
                        />
                        <stop
                          offset="95%"
                          stopColor="var(--color-tasks)"
                          stopOpacity={0.02}
                        />
                      </linearGradient>
                    </defs>
                    <CartesianGrid
                      vertical={false}
                      stroke="rgba(255,255,255,0.06)"
                    />
                    <XAxis
                      dataKey="day"
                      tickLine={false}
                      axisLine={false}
                      tickMargin={8}
                    />
                    <ChartTooltip content={<ChartTooltipContent />} />
                    <Area
                      type="monotone"
                      dataKey="tasks"
                      stroke="var(--color-tasks)"
                      strokeWidth={2}
                      fill="url(#fillTasks)"
                    />
                  </AreaChart>
                </ChartContainer>
              )}
            </CardContent>
          </Card>

          <Card className="rounded-3xl border-border/70 bg-card/80 py-5 shadow-none">
            <CardHeader className="flex flex-row items-center justify-between gap-3 px-5">
              <div>
                <CardTitle className="text-base font-medium">Recent tasks</CardTitle>
                <CardDescription className="mt-1">
                  Newest work recorded by the gateway
                </CardDescription>
              </div>
              <Button
                variant="outline"
                size="sm"
                className="rounded-full"
                onClick={() => onNavigate("Tasks")}
              >
                Open tasks
              </Button>
            </CardHeader>
            <CardContent className="px-5">
              {!recent.length ? (
                <div className="rounded-2xl border border-dashed border-border/70 px-4 py-8 text-center text-sm text-muted-foreground">
                  No tasks reported
                </div>
              ) : (
                <div className="rounded-2xl border border-border/60">
                  <Table>
                    <TableHeader>
                      <TableRow className="border-border/60 hover:bg-transparent">
                        <TableHead>Task</TableHead>
                        <TableHead>Kind</TableHead>
                        <TableHead className="text-right">Status</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {recent.map((task) => (
                        <TableRow key={task.id} className="border-border/60">
                          <TableCell className="max-w-[320px] whitespace-normal">
                            <p className="truncate font-medium">{task.title}</p>
                            {task.result && (
                              <p className="truncate text-xs text-muted-foreground">
                                {task.result}
                              </p>
                            )}
                          </TableCell>
                          <TableCell className="text-muted-foreground">
                            {task.kind}
                          </TableCell>
                          <TableCell className="text-right">
                            <Badge variant={statusVariant(task.status)}>
                              {task.status}
                            </Badge>
                          </TableCell>
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>
                </div>
              )}
            </CardContent>
          </Card>
        </div>

        <div className="space-y-4">
          <Card className="rounded-3xl border-border/70 bg-card/80 py-5 shadow-none">
            <CardHeader className="px-5">
              <CardTitle className="flex items-center gap-2 text-base font-medium">
                <CircleGauge className="size-4 text-primary" aria-hidden="true" />
                Task completion
              </CardTitle>
              <CardDescription>
                {total ? `${done} of ${total} tasks done` : "No tasks recorded yet"}
              </CardDescription>
            </CardHeader>
            <CardContent className="px-5">
              <div className="relative mx-auto h-[190px] w-full max-w-[260px]">
                <ChartContainer
                  config={gaugeConfig}
                  className="aspect-square h-full w-full"
                >
                  <RadialBarChart
                    data={gaugeData}
                    startAngle={210}
                    endAngle={-30}
                    innerRadius="72%"
                    outerRadius="100%"
                  >
                    <PolarAngleAxis
                      type="number"
                      domain={[0, 100]}
                      tick={false}
                    />
                    <RadialBar
                      dataKey="value"
                      background={{ fill: "rgba(255,255,255,0.07)" }}
                      cornerRadius={12}
                      fill="var(--color-value)"
                    />
                  </RadialBarChart>
                </ChartContainer>
                <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center pt-4">
                  <span className="text-3xl font-medium tracking-tight">
                    {completion === null ? "—" : `${completion}%`}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    Tasks completed
                  </span>
                </div>
              </div>
              <div className="mt-2 grid grid-cols-2 gap-2 text-sm">
                <div className="rounded-xl border border-border/60 bg-background/40 px-3 py-2">
                  <div className="text-xs text-muted-foreground">Done</div>
                  <div className="font-medium">{done}</div>
                </div>
                <div className="rounded-xl border border-border/60 bg-background/40 px-3 py-2">
                  <div className="text-xs text-muted-foreground">Open</div>
                  <div className="font-medium">{open}</div>
                </div>
              </div>
            </CardContent>
          </Card>

          <Card className="rounded-3xl border-border/70 bg-card/80 py-5 shadow-none">
            <CardHeader className="px-5">
              <CardTitle className="flex items-center gap-2 text-base font-medium">
                <Server className="size-4 text-primary" aria-hidden="true" />
                Phone report
              </CardTitle>
              <CardDescription>
                Encrypted relay · {stamp ? `report ${stamp}` : "waiting for report"}
              </CardDescription>
            </CardHeader>
            <CardContent className="space-y-3 px-5">
              <div className="flex flex-wrap gap-2">
                {reportGroups.map((group) => (
                  <div
                    key={group}
                    className="flex-1 rounded-xl border border-border/60 bg-background/40 px-3 py-2"
                  >
                    <div className="text-xs text-muted-foreground">{group}</div>
                    <div className="text-lg font-medium">
                      {(report[group] ?? []).length}
                    </div>
                  </div>
                ))}
              </div>
              <p className="text-xs leading-relaxed text-muted-foreground">
                Direct mode reads live gateway data. Without a gateway URL,
                requests use the encrypted relay to the phone.
              </p>
              {history.length > 0 && (
                <div className="space-y-2">
                  <div className="text-xs font-medium uppercase tracking-[0.16em] text-muted-foreground">
                    Recent requests
                  </div>
                  {history.slice(0, 3).map((item) => (
                    <div
                      key={item.id}
                      className="flex items-start gap-2 rounded-xl border border-border/60 bg-background/40 px-3 py-2 text-sm"
                    >
                      <Users
                        className="mt-0.5 size-3.5 shrink-0 text-primary"
                        aria-hidden="true"
                      />
                      <div className="min-w-0">
                        <div className="truncate font-medium">{item.kind}</div>
                        <div className="truncate text-xs text-muted-foreground">
                          {item.result ?? "pending"}
                        </div>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </CardContent>
          </Card>
        </div>
      </div>
    </div>
  );
}
