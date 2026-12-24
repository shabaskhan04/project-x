# Device Management

The dashboard has one Devices page (`Devices`) that shows X Core and X Cortex
individually through one authenticated interface. Future authorized compute
nodes can appear in the same registry; `GET /v1/devices` already returns known
worker node IDs with an honest `connection_status: "unknown"`.

## API

- `GET /v1/devices` (scope `status`) returns `{ts, devices:[core, cortex],
  nodes:[...], actions:{...}}`.
- `POST /v1/devices` (scope `admin`) runs an action:
  `{"action":"rename","target":"core|cortex","name":"..."}` and other actions
  listed below. Disruptive actions require owner confirmation in the UI and
  `"confirm":true` for `rebuild_graph` and `remove_device`.

## Telemetry fields per device

Device name, role, connection status, last heartbeat, CPU utilization, RAM
used/available/total, process RSS and peak RSS (Core), storage free/total,
battery percentage, charging status, battery temperature, CPU temperature when
available, runtime uptime, runtime version, network latency, active processes,
active jobs/tasks, current workload, resource governor profile, service health
and synchronization status.

Missing values are JSON `null` and render as `unavailable`. Nothing is
simulated. X Core reads local telemetry from the gateway process and system
probes. X Cortex values come only from the paired mutual-TLS `cluster.health`
call. When Cortex is offline, the last successful health snapshot cached on
X Core is returned with `stale: true`, `fetched_at` and `connection_status:
"offline"`. When Core itself is unreachable, the dashboard shows its
browser-cached last dataset with a timestamp and `Stale` badge.

## Authorized actions

| Action | Behavior |
| --- | --- |
| `rename` | Stores an owner-editable display name in the gateway registry (`device_meta`). Cortex names live in the X Core registry. |
| `refresh` | Returns fresh registry data. |
| `diagnostics` | Returns local probes/telemetry for Core, Cortex peer health/status when reachable, and provider configuration summary. Never returns keys. |
| `pause_workloads` | Pauses morning brief, cloud queue and (when live) Cortex proactive suggestions; records prior proactive state. |
| `resume_workloads` | Resumes brief and cloud queue and restores proactive only if it was previously enabled. |
| `sync` | Triggers an authenticated incremental push to Cortex; reports errors honestly. |
| `rebuild_graph` | Requires `confirm:true`; calls Cortex `graph.rebuild`, resets the outbound cursor to zero and replays canonical changes. Canonical memory is never touched on Cortex. |
| `logs` | Reads only `JARVIS_LOG_FILE` (if configured), returns at most the last 100 lines, removes control characters and lines matching known secrets or secret-like patterns. No arbitrary path input. |
| `reconnect` | Clears the peer circuit breaker and re-checks Cortex health. |
| `restart_service` | Returns `supported:false`: the gateway does not expose remote process restart over the network. Use the on-device service script. The UI button is disabled. |
| `resource_profile` | Returns `supported:false`: profiles are set by `CORTEX_RESERVE_MB` / governor settings on the device and need a daemon restart. The UI button is disabled. |
| `remove_device` | Returns `supported:false` after confirmation: trust removal requires deleting `peer.der` on both devices, which this network endpoint does not do. The UI button is disabled. |

No arbitrary shell execution is exposed. Actions run under the gateway's
existing owner `admin` scope, rate limits and audit log.

## CLI

```sh
xcore nodes            # legacy nodes list
xcore nodes status     # same device registry as GET /v1/devices
xcore nodes test       # Cortex diagnostics via POST /v1/devices
```

## Offline and degraded states

- Cortex offline: Core pages keep working; Cortex card shows offline with
  last-known cached values and timestamps.
- Primary gateway unreachable: dashboard shows the last browser-cached dataset
  with a stale badge; live actions fail with a clear message.
- Unsupported or failed actions show the returned error; they never show a
  success state.
