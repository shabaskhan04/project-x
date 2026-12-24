"use client";

import { useEffect, useRef, useState } from "react";
import type { LucideIcon } from "lucide-react";
import {
  Activity,
  Archive,
  Bell,
  Brain,
  Calendar,
  Cpu,
  FileDiff,
  KeyRound,
  Layers,
  LayoutDashboard,
  Lightbulb,
  ListChecks,
  Lock,
  LogOut,
  MessageSquare,
  Mic,
  Network,
  Bot,
  Workflow,
  Plug,
  RadioTower,
  Route,
  Search,
  Send,
  Server,
  ShieldAlert,
  ShieldCheck,
  Smartphone,
  Sparkles,
  Vault as VaultIcon,
} from "lucide-react";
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
import { cn } from "@/lib/utils";
import { derive, openBox, seal } from "./crypto";
import Cortex from "./cortex";
import Devices from "./devices";
import Vault from "./vault";
import Overview from "./overview";
import Telemetry from "./telemetry";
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
type Any = Record<string, any>;
type Api = (path: string, body?: unknown) => Promise<any>;

const pageGroups: { label: string; pages: string[] }[] = [
  {
    label: "Overview",
    pages: ["Overview", "Telemetry"],
  },
  {
    label: "Assistant",
    pages: [
      "Chat",
      "Conversations",
      "Voice",
      "Tasks",
      "Reminders",
      "Approvals",
      "Notifications",
      "Progress",
    ],
  },
  {
    label: "Intelligence",
    pages: ["Memory", "Knowledge graph", "Decisions"],
  },
  { label: "Agents", pages: ["Agents"] },
  { label: "Automation", pages: ["Workflows", "Proactive"] },
  {
    label: "Infrastructure",
    pages: [
      "Devices",
      "Cortex",
      "Queue",
      "Workers",
      "MCP",
      "Patches",
      "Backup",
      "Device",
    ],
  },
  {
    label: "Settings",
    pages: [
      "Providers",
      "Routing",
      "Local models",
      "Embeddings",
      "Google",
      "Telegram",
      "Privacy",
      "Vault",
    ],
  },
];

const pageIcons: Record<string, LucideIcon> = {
  Overview: LayoutDashboard,
  Chat: MessageSquare,
  Conversations: MessageSquare,
  Tasks: ListChecks,
  Approvals: ShieldCheck,
  Progress: Activity,
  Memory: Brain,
  Decisions: Lightbulb,
  Reminders: Bell,
  Providers: KeyRound,
  Routing: Route,
  "Local models": Cpu,
  Embeddings: Layers,
  Google: Calendar,
  MCP: Plug,
  Telegram: Send,
  Voice: Mic,
  Queue: RadioTower,
  Workers: Server,
  Patches: FileDiff,
  Telemetry: RadioTower,
  Backup: Archive,
  Devices: Smartphone,
  Notifications: Bell,
  Device: Smartphone,
  Privacy: ShieldAlert,
  Vault: VaultIcon,
  Cortex: Sparkles,
  "Knowledge graph": Network,
  Agents: Bot,
  Workflows: Workflow,
  Proactive: Bell,
};

const pageDescriptions: Record<string, string> = {
  Overview:
    "Live status, task activity and recent work from the phone gateway.",
  Devices:
    "X Core and X Cortex telemetry, health and authorized management actions.",
  Notifications:
    "Owner notifications and proactive delivery controls from the gateway.",
  Chat: "Talk to X. Replies come from the gateway; vault values stay out of requests.",
  Conversations: "Durable turns from every channel with route, memory source and job badges.",
  Tasks: "Durable task list from the gateway. Approve, cancel or resume work.",
  Approvals: "Tasks that wait for your explicit approval before they run.",
  Progress: "Finished and closed tasks with their recorded results.",
  Memory: "Browse reported facts and chunks, and correct them safely.",
  Decisions: "Recorded choices with their reasons and sources.",
  Reminders: "Local reminders stored on the phone. They survive restarts.",
  Providers: "Bring your own provider key. Keys stay sealed on the gateway.",
  Routing: "Choose which backend serves each role. Manual mode never falls back.",
  "Local models": "Register local GGUF models for offline answers.",
  Embeddings: "Versioned embedding indexes for private retrieval.",
  Google: "Shared Google OAuth accounts with minimum scopes.",
  MCP: "Configured MCP servers and integrations.",
  Telegram: "Telegram bot pairing and delivery settings.",
  Voice: "Voice capability status, wake-word readiness and phone speech settings.",
  Queue: "Offline cloud questions waiting for a safe connection. Cancel a job here.",
  Workers: "Linux worker nodes, cluster nodes and their leases.",
  Patches: "Proposed worker patches that wait for your decision.",
  Telemetry:
    "All gateway endpoints, phone report groups, heartbeats, snapshots and relay requests.",
  Backup: "Encrypted Supabase backup and local snapshots.",
  Device: "Phone status, nodes and reachability.",
  Privacy: "Privacy guarantees reported by the live gateway.",
  Vault: "Open a private vault file on this device. Values hide after 15 seconds.",
  Cortex: "Device B health, routing, synchronization and Device A telemetry.",
  "Knowledge graph": "Explore entities and relationships with evidence and time filters.",
  Agents: "Registered Cortex agents, execution and run timeline.",
  Workflows: "Manage workflows, edit definitions, dry-run and review history.",
  Proactive: "Quiet hours, limits, duplicate suppression and proactive history.",
};

const quickPages = ["Overview", "Chat", "Tasks", "Memory", "Workers", "Backup"];
const groups: Record<string, string[]> = {
  Status: ["Health", "Queues", "Errors"],
  Memory: ["Facts", "Chunks"],
  "Reminders / Schedules": ["Reminders", "Schedules"],
  "Jobs / Agents": ["Progress", "Transcripts"],
  Nodes: ["Nodes"],
  Settings: ["Policies", "MCP servers", "Spend caps"],
};

function BrandMark({ className }: { className?: string }) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        "flex size-10 shrink-0 items-center justify-center rounded-2xl bg-primary text-primary-foreground shadow-[0_0_26px_rgba(99,226,138,0.35)]",
        className,
      )}
    >
      <svg
        viewBox="0 0 24 24"
        className="size-5"
        fill="none"
        stroke="currentColor"
        strokeWidth="2.4"
        strokeLinecap="round"
        strokeLinejoin="round"
      >
        <path d="M5 18V6l7 6 7-6v12" />
      </svg>
    </span>
  );
}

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

  if (!session) {
    return (
      <main className="surface-grid flex min-h-svh items-center justify-center p-4 sm:p-6">
        <div className="w-full max-w-md">
          <div className="mb-6 flex items-center justify-center gap-3">
            <BrandMark />
            <span className="text-xs font-medium uppercase tracking-[0.22em] text-muted-foreground">
              Project-X
            </span>
          </div>
          <Card className="rounded-3xl border-border/70 bg-card/90 py-7 shadow-2xl shadow-black/50">
            <CardHeader className="px-6">
              <div className="mb-3 flex size-10 items-center justify-center rounded-2xl bg-primary/15 text-primary">
                <Sparkles className="size-5" aria-hidden="true" />
              </div>
              <h1 className="text-2xl font-medium tracking-tight">
                Owner access
              </h1>
              <CardDescription>
                Sign in to view your devices and manage queued requests.
              </CardDescription>
            </CardHeader>
            <CardContent className="px-6">
              <form
                className="space-y-4"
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
                    // Direct mode does not need an encrypted device report.
                    // When no report-producing device is paired, open the
                    // live gateway views immediately instead of blocking on a
                    // relay.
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
                <div className="space-y-2">
                  <Label htmlFor="email">Email</Label>
                  <Input
                    id="email"
                    name="email"
                    type="email"
                    autoComplete="username"
                    required
                    placeholder="owner@example.com"
                    className="h-11 rounded-xl bg-background/60"
                  />
                </div>
                <div className="space-y-2">
                  <Label htmlFor="password">Password</Label>
                  <Input
                    id="password"
                    name="password"
                    type="password"
                    autoComplete="current-password"
                    required
                    className="h-11 rounded-xl bg-background/60"
                  />
                </div>
                <Button
                  type="submit"
                  disabled={busy}
                  className="h-11 w-full rounded-xl text-sm font-medium"
                >
                  Sign in
                </Button>
                <output className="block min-h-5 text-sm text-destructive">
                  {error}
                </output>
              </form>
            </CardContent>
          </Card>
          <p className="mt-5 text-center text-xs text-muted-foreground">
            Dashboard on Vercel · gateway API from X on the phone.
          </p>
        </div>
      </main>
    );
  }

  if (!key) {
    return (
      <main className="surface-grid flex min-h-svh items-center justify-center p-4 sm:p-6">
        <div className="w-full max-w-md">
          <div className="mb-6 flex items-center justify-center gap-3">
            <BrandMark />
            <span className="text-xs font-medium uppercase tracking-[0.22em] text-muted-foreground">
              Project-X
            </span>
          </div>
          <Card className="rounded-3xl border-border/70 bg-card/90 py-7 shadow-2xl shadow-black/50">
            <CardHeader className="px-6">
              <div className="mb-3 flex size-10 items-center justify-center rounded-2xl bg-primary/15 text-primary">
                <Lock className="size-5" aria-hidden="true" />
              </div>
              <h1 className="text-2xl font-medium tracking-tight">
                Unlock device
              </h1>
              <CardDescription>
                Choose a paired device and enter its dashboard passphrase.
              </CardDescription>
            </CardHeader>
            <CardContent className="px-6">
              <form
                className="space-y-4"
                onSubmit={async (e) => {
                  e.preventDefault();
                  wait(true);
                  fail("");
                  const pass = String(
                    new FormData(e.currentTarget).get("pass"),
                  );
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
                <div className="space-y-2">
                  <Label htmlFor="device">Device</Label>
                  <select
                    id="device"
                    required
                    value={device}
                    onChange={(e) => select(e.target.value)}
                    disabled={busy}
                    className="h-11 w-full rounded-xl border border-input bg-background/60 px-3 text-sm outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50"
                  >
                    <option value="">Choose a device</option>
                    {session.devices.map((d) => (
                      <option key={d.device_id} value={d.device_id}>
                        {d.name} · {d.device_id}
                      </option>
                    ))}
                  </select>
                </div>
                <div className="space-y-2">
                  <Label htmlFor="pass">Dashboard passphrase</Label>
                  <Input
                    id="pass"
                    required
                    name="pass"
                    type="password"
                    autoComplete="off"
                    className="h-11 rounded-xl bg-background/60"
                  />
                </div>
                <div className="flex gap-2">
                  <Button
                    type="submit"
                    disabled={busy}
                    className="h-11 flex-1 rounded-xl"
                  >
                    Unlock
                  </Button>
                  <Button
                    type="button"
                    variant="outline"
                    disabled={busy}
                    onClick={lock}
                    className="h-11 rounded-xl"
                  >
                    <LogOut className="size-4" aria-hidden="true" />
                    Sign out
                  </Button>
                </div>
                <output className="block min-h-5 text-sm text-destructive">
                  {error}
                </output>
              </form>
            </CardContent>
          </Card>
        </div>
      </main>
    );
  }

  return (
    <Room
      api={api}
      device={device}
      secret={key}
      token={session.token}
      onLock={lock}
      busy={busy}
    />
  );
}

function Room({
  api,
  device,
  secret,
  token,
  onLock,
  busy,
}: {
  api: Api;
  device: string;
  secret: Uint8Array;
  token: string;
  onLock: () => void;
  busy: boolean;
}) {
  const [page, go] = useState("Overview");
  const [report, setReport] = useState<Report>({});
  const [stamp, date] = useState("");
  const [heartbeat, beat] = useState("");
  const [heartbeats, beats] = useState<{ ts?: string }[]>([]);
  const [snapshots, backup] = useState<Snapshot[]>([]);
  const [history, list] = useState<
    { id: string; kind: string; text: string; result?: string }[]
  >([]);
  const [offline, warn] = useState(false);
  const [query, search] = useState("");
  const [navQuery, filterPages] = useState("");
  const [notice, tell] = useState("");
  const [waiting, wait] = useState(false);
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
        beats(beats);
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
      tell(
        "Submission unconfirmed. Check recent requests before retrying.",
      );
      return false;
    } finally {
      wait(false);
    }
  }

  const visibleGroups = pageGroups
    .map((group) => ({
      ...group,
      pages: group.pages.filter((name) =>
        name.toLowerCase().includes(navQuery.trim().toLowerCase()),
      ),
    }))
    .filter((group) => group.pages.length > 0);

  return (
    <div className="min-h-svh p-2 sm:p-3 lg:p-5">
      <div className="mx-auto flex w-full max-w-[1680px] flex-col gap-4 lg:flex-row">
        <aside className="sticky top-5 hidden h-[calc(100svh-2.5rem)] w-16 shrink-0 flex-col items-center justify-between rounded-[2rem] border border-border/70 bg-card/70 py-5 lg:flex">
          <div className="flex flex-col items-center gap-6">
            <BrandMark />
            <nav aria-label="Shortcuts" className="flex flex-col items-center gap-2">
              {quickPages.map((name) => {
                const Icon = pageIcons[name];
                const active = page === name;
                return (
                  <button
                    key={name}
                    type="button"
                    title={name}
                    aria-label={`Go to ${name}`}
                    onClick={() => {
                      go(name);
                      tell("");
                      search("");
                    }}
                    className={cn(
                      "flex size-10 items-center justify-center rounded-full border transition-colors",
                      active
                        ? "border-primary/40 bg-primary/15 text-primary"
                        : "border-transparent text-muted-foreground hover:bg-accent hover:text-foreground",
                    )}
                  >
                    <Icon className="size-4" aria-hidden="true" />
                  </button>
                );
              })}
            </nav>
          </div>
          <div className="flex size-9 items-center justify-center rounded-full border border-primary/30 bg-primary/10 text-xs font-semibold text-primary">
            X
          </div>
        </aside>

        <aside className="w-full shrink-0 lg:sticky lg:top-5 lg:h-[calc(100svh-2.5rem)] lg:w-64 lg:overflow-y-auto lg:pr-2 xl:w-72">
          <div className="flex items-center gap-3 px-1">
            <BrandMark className="size-9 rounded-xl" />
            <div className="min-w-0">
              <div className="text-sm font-medium tracking-tight">Project-X</div>
              <div className="text-xs text-muted-foreground">Control room</div>
            </div>
          </div>

          <div className="mt-6 hidden items-center gap-3 px-1 lg:flex">
            <div className="flex size-10 items-center justify-center rounded-full border border-primary/30 bg-primary/10 text-sm font-semibold text-primary">
              X
            </div>
            <div className="min-w-0">
              <div className="truncate text-sm font-medium">Owner</div>
              <div className="truncate text-xs text-muted-foreground">
                Private workspace
              </div>
            </div>
            <span className="ml-auto size-2 rounded-full bg-primary shadow-[0_0_12px_rgba(99,226,138,0.8)]" />
          </div>

          <div className="mt-6 hidden px-1 lg:block">
            <div className="text-4xl font-normal leading-[1.05] tracking-tight">
              Control
              <br />
              room
            </div>
          </div>

          <div className="relative mt-5 lg:mt-6">
            <Search
              className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground"
              aria-hidden="true"
            />
            <Input
              type="search"
              value={navQuery}
              onChange={(e) => filterPages(e.target.value)}
              placeholder="Search pages"
              aria-label="Search pages"
              className="h-10 rounded-full border-border/70 bg-card/70 pl-9 text-sm"
            />
          </div>

          <nav aria-label="Pages" className="mt-5 space-y-4 px-1">
            {visibleGroups.map((group) => (
              <div key={group.label}>
                <div className="mb-1.5 px-3 text-[0.65rem] font-medium uppercase tracking-[0.18em] text-muted-foreground">
                  {group.label}
                </div>
                <div className="flex flex-wrap gap-1.5 lg:flex-col lg:flex-nowrap lg:gap-1">
                  {group.pages.map((name) => {
                    const Icon = pageIcons[name];
                    const active = page === name;
                    return (
                      <button
                        key={name}
                        type="button"
                        aria-pressed={active}
                        onClick={() => {
                          go(name);
                          tell("");
                          search("");
                        }}
                        className={cn(
                          "flex items-center justify-start gap-2.5 rounded-full px-3 py-2 text-left text-sm transition-colors",
                          active
                            ? "bg-primary font-medium text-primary-foreground"
                            : "text-muted-foreground hover:bg-accent hover:text-foreground",
                        )}
                      >
                        <Icon className="size-4" aria-hidden="true" />
                        <span>{name}</span>
                      </button>
                    );
                  })}
                </div>
              </div>
            ))}
            {!visibleGroups.length && (
              <p className="px-3 text-sm text-muted-foreground">
                No pages match
              </p>
            )}
          </nav>

          <div className="mt-6 rounded-2xl border border-border/70 bg-card/70 p-3">
            <div className="flex items-center gap-2 text-xs text-muted-foreground">
              <span className="size-2 rounded-full bg-primary" />
              Hosted on Vercel · API from A10
            </div>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={onLock}
              disabled={busy}
              className="mt-3 w-full justify-start rounded-full text-muted-foreground hover:text-foreground"
            >
              <LogOut className="size-4" aria-hidden="true" />
              Sign out
            </Button>
          </div>
        </aside>

        <main className="min-w-0 flex-1 pb-10">
          <header className="mb-6 flex flex-wrap items-center justify-between gap-3 rounded-[1.5rem] border border-border/60 bg-card/50 px-4 py-3">
            <div className="flex items-center gap-2 text-sm text-muted-foreground">
              <span className="size-1.5 rounded-full bg-primary" />
              Project-X
              <span className="text-border">/</span>
              <span className="text-foreground">{page}</span>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <span className="rounded-full border border-border/70 bg-background/60 px-3 py-1 text-xs text-muted-foreground">
                Vercel dashboard
              </span>
              <span className="rounded-full border border-border/70 bg-background/60 px-3 py-1 text-xs text-muted-foreground">
                API from A10
              </span>
            </div>
          </header>

          <div className="mb-6">
            <h1 className="text-3xl font-medium tracking-tight sm:text-4xl">
              {page}
            </h1>
            <p className="mt-2 max-w-2xl text-sm text-muted-foreground">
              {pageDescriptions[page]}
            </p>
          </div>

          <div className="space-y-4">
            {!stamp && (
              <p className="rounded-xl border border-border/60 bg-card/60 px-4 py-3 text-sm text-muted-foreground">
                Waiting for an encrypted device report. Requests are disabled.
              </p>
            )}
            {offline && (
              <output className="block rounded-xl border border-amber-400/25 bg-amber-400/10 px-4 py-3 text-sm text-amber-200">
                Refresh failed. Displayed data may be stale.
              </output>
            )}

            {page === "Overview" && (
              <Overview
                token={token}
                report={report}
                stamp={stamp}
                heartbeat={heartbeat}
                history={history}
                offline={offline}
                onNavigate={go}
              />
            )}
            {page === "Conversations" && <Conversations token={token} />}
            {page === "Tasks" && <Tasks token={token} />}
            {page === "Approvals" && (
              <Tasks token={token} status="waiting_approval" />
            )}
            {page === "Progress" && <Tasks token={token} finished />}
            {page === "Workers" && (
              <div className="space-y-4">
                <Workers token={token} />
                <Direct token={token} path="/v1/nodes" />
              </div>
            )}
            {page === "Patches" && <Workers token={token} patchesOnly />}
            {page === "MCP" && <Direct token={token} path="/v1/integrations" />}
            {page === "Providers" && <Providers token={token} />}
            {page === "Routing" && <Routing token={token} />}
            {page === "Local models" && <Models token={token} />}
            {page === "Embeddings" && <Embeddings token={token} />}
            {page === "Google" && <Google token={token} />}
            {page === "Reminders" && <Reminders token={token} />}
            {page === "Decisions" && (
              <div className="space-y-4">
                <Direct token={token} path="/v1/decisions" />
                <Direct token={token} path="/v1/conflicts" />
              </div>
            )}
            {page === "Telemetry" && (
              <Telemetry
                token={token}
                report={report}
                stamp={stamp}
                heartbeat={heartbeat}
                heartbeats={heartbeats}
                snapshots={snapshots}
                history={history}
                offline={offline}
              />
            )}
            {page === "Backup" && <Backup token={token} />}
            {page === "Devices" && <Devices token={token} />}
            {page === "Device" && (
              <div className="space-y-4">
                <Direct token={token} path="/v1/status" />
                <Direct token={token} path="/v1/nodes" />
              </div>
            )}
            {page === "Telegram" && <SettingsPanel token={token} />}
            {page === "Voice" && (
              <div className="space-y-4">
                <VoiceStatus token={token} />
                <SettingsPanel token={token} />
              </div>
            )}
            {page === "Queue" && <QueuePanel token={token} />}
            {page === "Privacy" && <SettingsPanel token={token} />}
            {page === "Vault" && <Vault device={device} />}
            {(page === "Cortex" ||
              page === "Knowledge graph" ||
              page === "Agents" ||
              page === "Workflows" ||
              page === "Notifications" ||
              page === "Proactive") && <Cortex token={token} page={page} />}

            {page === "Chat" && (
              <Chat token={token} relay={send} canRelay={!!stamp} />
            )}
            {page === "Memory" && (
              <div className="space-y-4">
                <MemoryTools token={token} />
                <MemoryChunks token={token} />
                <div className="relative">
                  <Label
                    htmlFor="memory-search"
                    className="mb-2 block text-sm text-muted-foreground"
                  >
                    Search memory
                  </Label>
                  <Input
                    id="memory-search"
                    type="search"
                    value={query}
                    onChange={(e) => search(e.target.value)}
                    placeholder="Filter reported entries"
                    className="h-10 rounded-xl bg-card/70"
                  />
                </div>
                <Direct token={token} path="/v1/decisions" />
                <Direct token={token} path="/v1/conflicts" />
              </div>
            )}

            {groups[page]?.map((group) => {
              const entries = report[group] ?? [];
              return (
                <Card
                  key={group}
                  className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none"
                >
                  <CardHeader className="flex flex-row items-center justify-between gap-3 px-5">
                    <CardTitle className="text-base font-medium">{group}</CardTitle>
                    <Badge variant="secondary">{entries.length}</Badge>
                  </CardHeader>
                  <CardContent className="space-y-3 px-5">
                    {!entries.length && (
                      <p className="text-sm text-muted-foreground">
                        No reported entries
                      </p>
                    )}
                    {entries.map((text, index) => {
                      if (!text.toLowerCase().includes(query.toLowerCase()))
                        return null;
                      return page === "Memory" || page === "Settings" ? (
                        <form
                          key={index + text}
                          className="space-y-3 rounded-2xl border border-border/60 bg-background/40 p-4"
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
                          <label className="block text-sm text-muted-foreground">
                            {group} {index + 1}
                            <Textarea
                              name="edit"
                              defaultValue={text}
                              required
                              maxLength={2000}
                              className="mt-2 min-h-20 bg-background/60"
                            />
                          </label>
                          <Button type="submit" size="sm" disabled={busy}>
                            Request edit
                          </Button>
                        </form>
                      ) : (
                        <p key={index} className="text-sm text-muted-foreground">
                          {text}
                        </p>
                      );
                    })}
                  </CardContent>
                </Card>
              );
            })}

            <output className="block text-sm text-amber-200">{notice}</output>

            {["Chat", "Memory", "Settings", "Status"].includes(page) && (
              <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
                <CardHeader className="px-5">
                  <CardTitle className="text-base font-medium">
                    Recent requests
                  </CardTitle>
                </CardHeader>
                <CardContent className="space-y-3 px-5">
                  {!history.length && (
                    <p className="text-sm text-muted-foreground">
                      No recent requests
                    </p>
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
                      <span className="text-xs text-muted-foreground">
                        {m.result ?? "pending"}
                      </span>
                    </article>
                  ))}
                </CardContent>
              </Card>
            )}
          </div>
        </main>
      </div>
    </div>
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

function taskBadge(status: string) {
  if (status === "done") return "default" as const;
  if (status === "waiting_approval" || status === "queued") return "secondary" as const;
  if (status === "failed" || status === "unknown") return "destructive" as const;
  return "outline" as const;
}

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
  const visible = items.filter(
    (t) =>
      (!status || t.status === status) &&
      (!kind || t.kind === kind) &&
      (!finished ||
        ["done", "failed", "cancelled", "unknown"].includes(t.status)),
  );
  return (
    <section className="space-y-3">
      <p className="text-sm text-muted-foreground">
        Live task state from the phone. A task that waits for approval shows the
        approval count. The result is the recorded reply.
      </p>
      {!items.length && (
        <Card className="rounded-2xl border-dashed border-border/70 bg-card/70 py-10 text-center shadow-none">
          <CardContent className="text-sm text-muted-foreground">
            No tasks reported
          </CardContent>
        </Card>
      )}
      {visible.map((t) => (
        <article
          key={t.id}
          className="rounded-2xl border border-border/70 bg-card/80 p-4 shadow-none"
        >
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                <span>#{t.id}</span>
                <Badge variant={taskBadge(t.status)}>{t.status}</Badge>
                <span>{t.kind}</span>
                <span>·</span>
                <span>{t.channel}</span>
                <span>·</span>
                <span>approvals {t.approvals}</span>
              </div>
              <p className="mt-2 break-words font-medium">{t.title}</p>
            </div>
            <div className="flex shrink-0 flex-wrap items-center gap-2">
              <Button
                size="sm"
                disabled={busy}
                onClick={() => act(t.id, "approve")}
                className="rounded-full"
              >
                Approve
              </Button>
              <Button
                size="sm"
                variant="outline"
                disabled={busy}
                onClick={() => act(t.id, "cancel")}
                className="rounded-full"
              >
                Cancel
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                onClick={() => act(t.id, "resume")}
                className="rounded-full"
              >
                Resume
              </Button>
            </div>
          </div>
          {t.next_action && (
            <p className="mt-2 text-xs text-muted-foreground">
              Next: {t.next_action}
            </p>
          )}
          {t.result && (
            <p className="mt-2 rounded-xl border border-border/60 bg-background/40 px-3 py-2 text-sm">
              Result: {t.result}
            </p>
          )}
        </article>
      ))}
      <output className="block text-sm text-amber-200">{note}</output>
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
function Workers({
  token,
  patchesOnly,
}: {
  token: string;
  patchesOnly?: boolean;
}) {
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
    <section className="space-y-4">
      {!patchesOnly && (
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardTitle className="text-base font-medium">Workers</CardTitle>
            <CardDescription>
              Registered worker nodes and their current task.
            </CardDescription>
          </CardHeader>
          <CardContent className="space-y-3 px-5">
            {!workers.length && (
              <p className="text-sm text-muted-foreground">
                No workers registered
              </p>
            )}
            {workers.map((w) => (
              <article
                key={w.id}
                className="flex items-center justify-between gap-3 rounded-2xl border border-border/60 bg-background/40 px-4 py-3"
              >
                <div className="flex items-center gap-2">
                  <span
                    className={cn(
                      "size-2 rounded-full",
                      w.status === "offline" ? "bg-muted-foreground" : "bg-primary",
                    )}
                  />
                  <strong className="text-sm font-medium">{w.name}</strong>
                  <span className="text-xs text-muted-foreground">
                    · {w.status}
                  </span>
                </div>
                <p className="text-xs text-muted-foreground">
                  Last seen {w.last_seen}
                  {w.lease_task != null && ` · task #${w.lease_task}`}
                </p>
              </article>
            ))}
          </CardContent>
        </Card>
      )}
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">Proposed patches</CardTitle>
          <CardDescription>
            Nothing is pushed or deployed without your decision.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-3 px-5">
          {!patches.length && (
            <p className="text-sm text-muted-foreground">No proposed patches</p>
          )}
          {patches.map((p) => (
            <article
              key={p.id}
              className="rounded-2xl border border-border/60 bg-background/40 p-4"
            >
              <strong className="text-sm font-medium">
                Patch #{p.id} · task #{p.task_id} · {p.status}
              </strong>
              <pre className="mt-3 max-h-64 overflow-auto rounded-xl border border-border/60 bg-black/50 p-3 text-xs text-muted-foreground">
                {p.patch.slice(0, 2000)}
              </pre>
              {p.status === "pending" && (
                <div className="mt-3 flex gap-2">
                  <Button
                    size="sm"
                    disabled={busy}
                    onClick={() => decide(p.id, "approve")}
                    className="rounded-full"
                  >
                    Approve
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={busy}
                    onClick={() => decide(p.id, "reject")}
                    className="rounded-full"
                  >
                    Reject
                  </Button>
                </div>
              )}
            </article>
          ))}
          <output className="block text-sm text-amber-200">{note}</output>
        </CardContent>
      </Card>
    </section>
  );
}

type Turn = {
  id: number;
  ts: number;
  channel: string;
  role: string;
  text: string;
  redacted: boolean;
  route: string | null;
  job_id: number | null;
  memory_ids: string | null;
  error: string | null;
  meta_json: string | null;
  latency_ms: number | null;
};
type QueueJob = {
  id: number;
  kind: string;
  state: string;
  question: string;
  result: string | null;
  reason: string | null;
  source_channel: string | null;
  reply_to: string | null;
  expires_at: number | null;
  created_at: number;
  updated_at: number;
  cancel_requested: number;
};
type Chunk = {
  id: number;
  text: string;
  ts: number | null;
  people: string;
  place: string | null;
  tags: string;
  origin: string;
  embedded: boolean;
};

// Durable turns from the gateway with route, source and job badges.
function Conversations({ token }: { token: string }) {
  const [items, setItems] = useState<Turn[]>([]);
  const [note, tell] = useState("");
  useEffect(() => {
    let stopped = false;
    async function load() {
      try {
        const response = await fetch("/api/direct?path=/v1/turns&limit=50", {
          headers: { Authorization: "Bearer " + token },
          cache: "no-store",
          signal: AbortSignal.timeout(15000),
        });
        if (!response.ok) throw Error();
        const data = await response.json();
        if (!stopped) {
          setItems(Array.isArray(data.items) ? data.items : []);
          tell("");
        }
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
  }, [token]);
  return (
    <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
      <CardHeader className="px-5">
        <CardTitle className="text-base font-medium">Conversations</CardTitle>
        <CardDescription>
          Newest first. Every channel writes to the same turn table.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-3 px-5">
        {!items.length && (
          <p className="text-sm text-muted-foreground">No turns yet</p>
        )}
        {items.map((t) => {
          let meta: Record<string, unknown> = {};
          try {
            meta = t.meta_json ? JSON.parse(t.meta_json) : {};
          } catch {
            meta = {};
          }
          return (
            <article
              key={t.id}
              className="rounded-xl border border-border/60 bg-background/40 px-3 py-2"
            >
              <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                <span>#{t.id}</span>
                <Badge variant="secondary">{t.channel}</Badge>
                <Badge variant="secondary">{t.role}</Badge>
                {t.route && <Badge>{t.route}</Badge>}
                {t.job_id != null && <Badge variant="outline">job #{t.job_id}</Badge>}
                {t.redacted && <Badge variant="destructive">redacted</Badge>}
                {meta.context_sent === true && (
                  <Badge variant="outline">context sent</Badge>
                )}
                {typeof meta.cloud_reason === "string" && (
                  <span>reason: {meta.cloud_reason}</span>
                )}
                {typeof meta.source === "string" && (
                  <span>source: {meta.source}</span>
                )}
              </div>
              <p className="mt-1 whitespace-pre-wrap text-sm">{t.text}</p>
              {t.memory_ids && (
                <p className="mt-1 text-xs text-primary">
                  memory: {t.memory_ids}
                </p>
              )}
              {t.error && (
                <p className="mt-1 text-xs text-amber-200">{t.error}</p>
              )}
            </article>
          );
        })}
        <output className="block text-sm text-amber-200">{note}</output>
      </CardContent>
    </Card>
  );
}

// Offline cloud queue with a single cancel action.
function QueuePanel({ token }: { token: string }) {
  const [items, setItems] = useState<QueueJob[]>([]);
  const [note, tell] = useState("");
  const [busy, wait] = useState(false);
  async function load() {
    try {
      const response = await fetch("/api/direct?path=/v1/queue", {
        headers: { Authorization: "Bearer " + token },
        cache: "no-store",
        signal: AbortSignal.timeout(15000),
      });
      if (!response.ok) throw Error();
      const data = await response.json();
      setItems(Array.isArray(data.items) ? data.items : []);
      tell("");
    } catch {
      tell("Gateway unreachable.");
    }
  }
  async function cancel(id: number) {
    wait(true);
    tell("");
    try {
      const response = await fetch("/api/direct", {
        method: "POST",
        headers: {
          Authorization: "Bearer " + token,
          "Content-Type": "application/json",
        },
        body: JSON.stringify({
          path: `/v1/queue/${id}/cancel`,
          method: "POST",
          body: {},
        }),
        cache: "no-store",
        signal: AbortSignal.timeout(15000),
      });
      if (!response.ok) throw Error();
      tell(`Job #${id} cancelled.`);
      await load();
    } catch {
      tell("Cancel failed.");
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
    <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
      <CardHeader className="px-5">
        <CardTitle className="text-base font-medium">Cloud queue</CardTitle>
        <CardDescription>
          Questions wait here while cloud is offline, disabled or capped.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-3 px-5">
        {!items.length && (
          <p className="text-sm text-muted-foreground">Queue is empty</p>
        )}
        {items.map((j) => (
          <article
            key={j.id}
            className="rounded-xl border border-border/60 bg-background/40 p-3"
          >
            <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
              <strong className="text-sm text-foreground">Job #{j.id}</strong>
              <Badge variant="secondary">{j.state}</Badge>
              {j.reason && <Badge variant="outline">{j.reason}</Badge>}
              {j.source_channel && <Badge variant="outline">{j.source_channel}</Badge>}
              {j.cancel_requested !== 0 && (
                <Badge variant="destructive">cancel requested</Badge>
              )}
            </div>
            <p className="mt-1 text-sm">{j.question}</p>
            {j.result && <p className="mt-1 text-xs text-primary">{j.result}</p>}
            {j.state === "queued" && (
              <Button
                size="sm"
                variant="outline"
                disabled={busy}
                className="mt-2 rounded-full"
                onClick={() => cancel(j.id)}
              >
                Cancel
              </Button>
            )}
          </article>
        ))}
        <output className="block text-sm text-amber-200">{note}</output>
      </CardContent>
    </Card>
  );
}

// Voice capability probe from the gateway. Missing tools stay visible.
function VoiceStatus({ token }: { token: string }) {
  const [data, setData] = useState<Record<string, unknown> | null>(null);
  const [note, tell] = useState("");
  useEffect(() => {
    let stopped = false;
    async function load() {
      try {
        const response = await fetch("/api/direct?path=/v1/voice/status", {
          headers: { Authorization: "Bearer " + token },
          cache: "no-store",
          signal: AbortSignal.timeout(15000),
        });
        if (!response.ok) throw Error();
        const body = await response.json();
        if (!stopped) {
          setData(body);
          tell("");
        }
      } catch {
        if (!stopped) tell("Gateway unreachable.");
      }
    }
    load();
    return () => {
      stopped = true;
    };
  }, [token]);
  return (
    <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
      <CardHeader className="px-5">
        <CardTitle className="text-base font-medium">Voice status</CardTitle>
        <CardDescription>
          Your phone reports which speech tools are present.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-3 px-5">
        {!data && <p className="text-sm text-muted-foreground">Waiting for data</p>}
        {data && (
          <div className="flex flex-wrap gap-2">
            {Object.entries(data).map(([key, value]) => (
              <Badge
                key={key}
                variant={value === true ? "default" : "secondary"}
              >
                {key}: {typeof value === "object" ? JSON.stringify(value) : String(value)}
              </Badge>
            ))}
          </div>
        )}
        <output className="block text-sm text-amber-200">{note}</output>
      </CardContent>
    </Card>
  );
}

// Captured memory chunks and embedding index state.
function MemoryChunks({ token }: { token: string }) {
  const [chunks, setChunks] = useState<Chunk[]>([]);
  const [embedding, setEmbedding] = useState<Record<string, unknown> | null>(null);
  const [note, tell] = useState("");
  useEffect(() => {
    let stopped = false;
    async function load() {
      try {
        const response = await fetch("/api/direct?path=/v1/memory/chunks", {
          headers: { Authorization: "Bearer " + token },
          cache: "no-store",
          signal: AbortSignal.timeout(15000),
        });
        if (!response.ok) throw Error();
        const data = await response.json();
        if (!stopped) {
          setChunks(Array.isArray(data.chunks) ? data.chunks : []);
          setEmbedding(data.embedding ?? null);
          tell("");
        }
      } catch {
        if (!stopped) tell("Gateway unreachable.");
      }
    }
    load();
    return () => {
      stopped = true;
    };
  }, [token]);
  return (
    <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
      <CardHeader className="px-5">
        <CardTitle className="text-base font-medium">Memory chunks</CardTitle>
        <CardDescription>
          Captured statements with source metadata. Secrets never appear here.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-3 px-5">
        {embedding && (
          <pre className="max-h-40 overflow-auto rounded-xl border border-border/60 bg-black/50 p-3 text-xs text-muted-foreground">
            {JSON.stringify(embedding, null, 2)}
          </pre>
        )}
        {!chunks.length && (
          <p className="text-sm text-muted-foreground">No memory chunks yet</p>
        )}
        {chunks.map((c) => (
          <article
            key={c.id}
            className="rounded-xl border border-border/60 bg-background/40 p-3"
          >
            <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
              <strong className="text-sm text-foreground">Chunk #{c.id}</strong>
              {c.people && <Badge variant="outline">{c.people}</Badge>}
              {c.place && <Badge variant="outline">{c.place}</Badge>}
              {c.tags && <Badge variant="secondary">{c.tags}</Badge>}
              {c.origin && <Badge variant="secondary">{c.origin}</Badge>}
              <Badge variant={c.embedded ? "default" : "outline"}>
                {c.embedded ? "embedded" : "lexical"}
              </Badge>
            </div>
            <p className="mt-1 text-sm">{c.text}</p>
          </article>
        ))}
        <output className="block text-sm text-amber-200">{note}</output>
      </CardContent>
    </Card>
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
        const response = await fetch(
          "/api/direct?path=" + encodeURIComponent(path),
          {
            headers: { Authorization: "Bearer " + token },
            cache: "no-store",
            signal: AbortSignal.timeout(15000),
          },
        );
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
    <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
      <CardContent className="space-y-3 px-5">
        <pre className="max-h-[420px] overflow-auto rounded-xl border border-border/60 bg-black/50 p-4 text-xs leading-relaxed text-muted-foreground">
          {data ? JSON.stringify(data, null, 2) : "Waiting for data"}
        </pre>
        <output className="block text-sm text-amber-200">{note}</output>
      </CardContent>
    </Card>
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
  const [items, setItems] = useState<Turn[]>([]);
  const [meta, setMeta] = useState<Record<string, unknown> | null>(null);
  const [note, tell] = useState("");
  const [busy, wait] = useState(false);
  async function load() {
    try {
      const response = await fetch("/api/direct?path=/v1/turns", {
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
      setItems(Array.isArray(data.items) ? data.items : []);
      setDirect(true);
    } catch {
      setDirect((known) => known ?? false);
    }
  }
  const cancelRef = useRef<AbortController | null>(null);
  async function ask(text: string): Promise<boolean> {
    tell("");
    wait(true);
    if (!direct) {
      try {
        return await relay("ask", text);
      } finally {
        wait(false);
      }
    }
    const controller = new AbortController();
    cancelRef.current = controller;
    setMeta(null);
    let reply = "";
    let done = false;
    try {
      const response = await fetch("/api/chat/stream", {
        method: "POST",
        headers: {
          Authorization: "Bearer " + token,
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ text }),
        cache: "no-store",
        signal: controller.signal,
      });
      if (response.status === 503) {
        setDirect(false);
        return await relay("ask", text);
      }
      if (!response.ok || !response.body) throw Error();
      const reader = response.body.getReader();
      const decoder = new TextDecoder();
      let buffer = "";
      const handle = (block: string) => {
        const payload = block
          .split("\n")
          .filter((line) => line.startsWith("data:"))
          .map((line) => line.slice(5).trim())
          .join("\n");
        if (!payload) return;
        let event: Any;
        try {
          event = JSON.parse(payload);
        } catch {
          return;
        }
        if (event.type === "chunk" && typeof event.text === "string") {
          reply += event.text;
          tell(reply);
        } else if (event.type === "done") {
          done = true;
          if (typeof event.reply === "string" && !reply) tell(event.reply);
          setMeta({
            route: event.route,
            job_id: event.job_id,
            memory_ids: event.memory_ids,
            cloud_reason: event.cloud_reason,
            context_sent: event.context_sent,
            first_token_ms: event.first_token_ms,
            elapsed_ms: event.elapsed_ms,
          });
        } else if (event.type === "error") {
          throw new Error(String(event.error ?? "Stream failed"));
        }
      };
      for (;;) {
        const { value, done: end } = await reader.read();
        if (end) break;
        buffer += decoder.decode(value, { stream: true });
        let cut = buffer.indexOf("\n\n");
        while (cut >= 0) {
          handle(buffer.slice(0, cut));
          buffer = buffer.slice(cut + 2);
          cut = buffer.indexOf("\n\n");
        }
      }
      if (buffer.trim()) handle(buffer);
      if (!done) tell(reply ? reply + "\n[stream interrupted]" : "Stream ended early.");
      await load();
      return true;
    } catch {
      if (controller.signal.aborted) {
        tell((reply ? reply + "\n" : "") + "[cancelled]");
        return false;
      }
      tell("Request failed.");
      return false;
    } finally {
      cancelRef.current = null;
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
    <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_320px]">
      <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
        <CardHeader className="px-5">
          <CardTitle className="text-base font-medium">Ask X</CardTitle>
          <CardDescription>
            {direct === true
              ? "Direct mode: this page reads and writes the live gateway."
              : direct === false
                ? "Relay mode: messages are encrypted and queued for the phone."
                : "Checking gateway..."}
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-4 px-5">
          <form
            className="space-y-3"
            onSubmit={async (e) => {
              e.preventDefault();
              const form = e.currentTarget;
              const text = String(
                new FormData(form).get("question") ?? "",
              );
              if (!text.trim()) return;
              // Clear before the request so a fast next message is not lost
              // when the reply arrives.
              form.reset();
              await ask(text);
            }}
          >
            <Label htmlFor="question" className="text-sm text-muted-foreground">
              Question
            </Label>
            <Textarea
              id="question"
              required
              name="question"
              maxLength={1000}
              disabled={busy}
              placeholder="Ask X something..."
              className="min-h-24 rounded-xl bg-background/60"
            />
            <p className="text-xs text-muted-foreground">
              Keep vault values and credentials out of requests.
            </p>
            <div className="flex flex-wrap items-center gap-2">
              <Button
                type="submit"
                disabled={busy || (!direct && !canRelay)}
                className="rounded-full px-5"
              >
                Send
              </Button>
              {busy && direct === true && (
                <Button
                  type="button"
                  variant="outline"
                  className="rounded-full px-5"
                  onClick={() => cancelRef.current?.abort()}
                >
                  Cancel stream
                </Button>
              )}
            </div>
          </form>
          {meta && (
            <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
              {typeof meta.route === "string" && (
                <Badge>{meta.route}</Badge>
              )}
              {typeof meta.job_id === "number" && (
                <Badge variant="outline">job #{meta.job_id}</Badge>
              )}
              {Array.isArray(meta.memory_ids) &&
                meta.memory_ids.length > 0 && (
                  <Badge variant="outline">
                    memory {meta.memory_ids.join(", ")}
                  </Badge>
                )}
              {typeof meta.cloud_reason === "string" && (
                <span>cloud: {meta.cloud_reason}</span>
              )}
              {meta.context_sent === true && (
                <Badge variant="outline">context sent</Badge>
              )}
              {typeof meta.first_token_ms === "number" && (
                <Badge variant="outline">
                  first token {meta.first_token_ms} ms
                </Badge>
              )}
            </div>
          )}
          <output className="block whitespace-pre-wrap rounded-xl border border-primary/25 bg-primary/10 px-4 py-3 text-sm text-foreground">
            {note}
          </output>
        </CardContent>
      </Card>
      {direct === true && (
        <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
          <CardHeader className="px-5">
            <CardTitle className="text-base font-medium">
              Shared conversations
            </CardTitle>
            <CardDescription>
              Recent turns with route, source and job badges.
            </CardDescription>
          </CardHeader>
          <CardContent className="space-y-3 px-5">
            {!items.length && (
              <p className="text-sm text-muted-foreground">
                No chat messages yet
              </p>
            )}
            {items.slice(0, 30).map((t) => (
              <article
                key={t.id}
                className="rounded-xl border border-border/60 bg-background/40 px-3 py-2"
              >
                <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                  <span>#{t.id}</span>
                  <Badge variant="secondary">{t.channel}</Badge>
                  <Badge variant="secondary">{t.role}</Badge>
                  {t.route && <Badge>{t.route}</Badge>}
                  {t.job_id != null && (
                    <Badge variant="outline">job #{t.job_id}</Badge>
                  )}
                  {t.redacted && (
                    <Badge variant="destructive">redacted</Badge>
                  )}
                </div>
                <p className="mt-1 text-sm">{t.text}</p>
                {t.memory_ids && (
                  <span className="mt-1 block text-xs text-primary">
                    memory {t.memory_ids}
                  </span>
                )}
              </article>
            ))}
          </CardContent>
        </Card>
      )}
    </div>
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
        signal: AbortSignal.timeout(20000),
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
    <Card className="rounded-2xl border-border/70 bg-card/80 py-5 shadow-none">
      <CardHeader className="px-5">
        <CardTitle className="text-base font-medium">
          Corrections, provenance and deletion
        </CardTitle>
        <CardDescription>
          Changes go to the live gateway and keep their source history.
        </CardDescription>
      </CardHeader>
      <CardContent className="grid gap-4 px-5 md:grid-cols-3">
        <form
          className="space-y-3 rounded-2xl border border-border/60 bg-background/40 p-4"
          onSubmit={async (e) => {
            e.preventDefault();
            const form = e.currentTarget;
            const data = new FormData(form);
            const key = String(data.get("key") ?? "").trim();
            const value = String(data.get("value") ?? "").trim();
            if (!key || !value) return;
            await post(
              { path: "/v1/chat", text: `correct my ${key} to ${value}` },
              true,
              "Correction sent.",
            );
            form.reset();
          }}
        >
          <div className="space-y-2">
            <Label htmlFor="correct-key">Fact key</Label>
            <Input
              id="correct-key"
              required
              name="key"
              maxLength={64}
              className="bg-background/60"
            />
          </div>
          <div className="space-y-2">
            <Label htmlFor="correct-value">New value</Label>
            <Input
              id="correct-value"
              required
              name="value"
              maxLength={80}
              className="bg-background/60"
            />
          </div>
          <Button type="submit" size="sm" disabled={busy}>
            Correct fact
          </Button>
        </form>
        <form
          className="space-y-3 rounded-2xl border border-border/60 bg-background/40 p-4"
          onSubmit={async (e) => {
            e.preventDefault();
            const form = e.currentTarget;
            const key = String(new FormData(form).get("key") ?? "").trim();
            if (!key) return;
            await post(
              { path: "/v1/chat", text: `where did you learn my ${key}?` },
              true,
              "Source lookup sent.",
            );
            form.reset();
          }}
        >
          <div className="space-y-2">
            <Label htmlFor="source-key">Fact key for source lookup</Label>
            <Input
              id="source-key"
              required
              name="key"
              maxLength={64}
              className="bg-background/60"
            />
          </div>
          <Button type="submit" size="sm" variant="outline" disabled={busy}>
            Show source
          </Button>
        </form>
        <form
          className="space-y-3 rounded-2xl border border-border/60 bg-background/40 p-4"
          onSubmit={async (e) => {
            e.preventDefault();
            const form = e.currentTarget;
            const key = String(new FormData(form).get("key") ?? "").trim();
            if (!key || !window.confirm("Delete the live fact for this key?"))
              return;
            await post(
              { path: "/v1/facts/delete", key },
              false,
              "Fact deleted.",
            );
            form.reset();
          }}
        >
          <div className="space-y-2">
            <Label htmlFor="delete-key">Fact key to delete</Label>
            <Input
              id="delete-key"
              required
              name="key"
              maxLength={64}
              className="bg-background/60"
            />
          </div>
          <Button
            type="submit"
            size="sm"
            variant="destructive"
            disabled={busy}
          >
            Delete fact
          </Button>
        </form>
      </CardContent>
      <CardContent className="px-5">
        <output className="block text-sm text-amber-200">{note}</output>
      </CardContent>
    </Card>
  );
}
