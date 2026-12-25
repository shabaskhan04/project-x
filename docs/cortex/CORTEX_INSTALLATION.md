# X Cortex (Secondary) Installation

X Cortex is Device B. It runs eight specialized agents, the knowledge graph,
relationship extraction, semantic indexing, context enrichment, memory
consolidation, research processing, background workflows, reflection,
proactive intelligence and distributed task execution. It keeps derived local
state, never stores canonical personal memory, and never needs the owner's
cloud API credentials or vault.

X Core works when X Cortex is offline. X Cortex reconnects and resumes
authorized work through the paired mutual-TLS peer.

## 1. Install the Cortex package

From the directory that holds the archives and `SHA256SUMS`:

```sh
su -c 'sh unified-install.sh --role cortex'
```

The installer selects `jarvis-cortex-<version>-aarch64.tar.zst` or
`...-armv7.tar.zst` from the device ABI, verifies checksums, extracts the
archive, validates the `ABI` file, backs up an older `cortexd` as
`cortexd.prev`, and runs `scripts/cortex-android-install.sh`. Target prefix:
`/data/adb/jarvis-cortex` (fallback `/data/local/jarvis-cortex`), mode 700,
with a Magisk `service.d` boot script.

The Cortex package contains `cortexd`, `cortex-bench`, `start-cortex.sh`,
`setup-wizard.sh`, `unified-install.sh`, Cortex docs and config examples.
The installer copies `setup-wizard.sh`, `start-cortex.sh` and
`scripts/cortex-android-install.sh` into the prefix, so they stay accessible
after installation, upgrade and rollback at `/data/adb/jarvis-cortex/`.

### Rooted Android requirements

- Root (`su`) and `/data/adb/service.d` for the boot script.
- `sh` (Android `mksh`; no Bash needed), `zstd` (or a `tar` that supports
  `--zstd`/`-I zstd`), `tar`, `sha256sum`, `awk`, `sed`, `mktemp`, `cp`, `mv`,
  `chmod`, `ln`, `cat`, `rm`, `id`, `timeout`, `cut`, `stat`, `getprop`.
- Prefix `/data/adb/jarvis-cortex` (fallback `/data/local/jarvis-cortex`) is
  mode 700, `state/` is mode 700, `cortex.env` and identity files are mode 600.

## 2. Role-first wizard (secondary path)

```sh
su -c 'sh /data/adb/jarvis-cortex/setup-wizard.sh'
```

The wizard is POSIX `sh` and runs with Android `/system/bin/sh` (mksh).

Choose `2) X Cortex - Secondary`. The wizard:

1. prints measured hardware values;
2. asks for device name, primary private address, storage and identity paths,
   RAM reserve (default 350 MB), heavy agent concurrency (1-2), graph depth,
   agent mode (`cloud` or `deterministic`) and tick interval;
3. generates this device's Ed25519 `node.der` and `key.der` if OpenSSL is
   present (mode 600, directory mode 700) and never overwrites existing files;
4. optionally accepts a copied primary `node.der` as `peer.der`;
5. writes `cortex.env` (mode 600) with `CORTEX_*` settings;
6. optionally installs `cortexd` and the boot service as root;
7. runs `cortexd nodes test <primary-address>` when `peer.der` and the binary
   are present;
8. prints the certificate exchange and pairing checklist.

It does not ask for or store cloud provider credentials. `CORTEX_AGENT_MODE=cloud`
means agent model requests go to Device A as `inference.request` over mutual
TLS; the provider key stays on Device A.

## 3. Pair both devices (mutual TLS)

Generate one identity per device (the wizard does this, or run manually):

```sh
openssl req -x509 -newkey ed25519 -nodes -subj /CN=jarvis.local \
  -addext subjectAltName=DNS:jarvis.local \
  -addext basicConstraints=critical,CA:FALSE \
  -keyout key.pem -outform DER -out node.der
openssl pkcs8 -topk8 -nocrypt -in key.pem -outform DER -out key.der
chmod 600 node.der key.der
```

Exchange exact pins (no CA): copy Device A `node.der` to Device B as
`peer.der`; copy Device B `node.der` to Device A as `peer.der`. Both files must
be mode 600 in the identity directory.

On Device B (`/data/adb/jarvis-cortex/cortex.env`):

```
CORTEX_ADDR=0.0.0.0:9844
CORTEX_DB=/data/adb/jarvis-cortex/state/cortex.db
CORTEX_GRAPH=/data/adb/jarvis-cortex/state/graph.db
CORTEX_MAIN=/data/adb/jarvis-cortex/state/main.db
CORTEX_IDENTITY_DIR=/data/adb/jarvis-cortex/state
CORTEX_RESERVE_MB=350
CORTEX_HEAVY_CONCURRENCY=1
CORTEX_GRAPH_DEPTH=2
CORTEX_AGENT_MODE=cloud
CORTEX_INFERENCE_PEER=<device-a-private-ip>:9845
CORTEX_INFERENCE_DIR=/data/adb/jarvis-cortex/state
```

On Device A (`deploy/cortex/primary.env.example`):

```
export JARVIS_CORTEX=1
export JARVIS_CORTEX_ADDR=<device-b-private-ip>:9844
export JARVIS_CORTEX_DIR=/data/adb/jarvis/identity
# optional alias: CORTEX_PEER_ADDR=<device-b-private-ip>:9844
```

Use home Wi-Fi LAN or private Tailscale addresses. Do not enable Tailscale
Funnel. Device A has no public listener.

Pairing/connectivity commands:

```sh
cortexd nodes pair <primary-private-ip>:9844
cortexd nodes test <cortex-private-ip>:9844
# On X Core:
xcore nodes test       # gateway diagnostics for the paired Cortex
xcore nodes status     # unified device view (same as GET /v1/devices)
```

## 4. Start and verify independently

```sh
# Manual foreground start on Device B
cd /data/adb/jarvis-cortex
. ./cortex.env
cortexd extension --db "$CORTEX_DB" --graph "$CORTEX_GRAPH" --main "$CORTEX_MAIN" "$CORTEX_ADDR"

# Local health
cortexd health --db /data/adb/jarvis-cortex/state/cortex.db \
  --graph /data/adb/jarvis-cortex/state/graph.db
```

Boot service: `/data/adb/service.d/jarvis-cortex.sh` waits for
`sys.boot_completed`, sleeps 20 seconds, then starts `cortexd extension` and
logs to `/data/adb/jarvis-cortex/state/cortex.log`.

Rebuild derived graph indexes from the dashboard Devices page (owner
confirmation required). It calls `graph.rebuild` on Cortex, resets the primary
outbound cursor to zero, and replays all canonical changes; canonical data is
never modified on Cortex.

## 5. Upgrade, rollback and uninstall

```sh
su -c 'sh unified-install.sh --role cortex --action upgrade'
su -c 'sh unified-install.sh --role cortex --action rollback'
su -c 'sh unified-install.sh --role cortex --action uninstall'
```

Upgrade keeps `cortex.env`, identity files, derived state and the retained
setup wizard. Rollback restores `cortexd.prev` and also keeps the wizard.
Uninstall removes the boot service and prefix as the existing Cortex installer
documents.

## 6. Boundaries

- No cloud API key is configured, requested or accepted on Device B.
- No vault value is stored on Device B.
- The optional local inference add-on is separate and disabled by default;
  standard Cortex installs do not need it.
- The `--main` value is only for workflow memory steps on Device B; the
  canonical store stays on Device A.
