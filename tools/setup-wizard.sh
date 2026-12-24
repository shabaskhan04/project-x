#!/usr/bin/env bash
# Project X interactive first-time setup wizard.
#
# The first question is always the device role:
#   1) X Core  - Primary
#   2) X Cortex - Secondary
#
# Primary setup collects owner preferences and an AI provider (or skips it),
# then hands off to the existing xcore.sh setup for service, dashboard, MCP,
# Google, embedding, voice and LAN configuration, starts the gateway and runs
# verification. Secondary setup never asks for cloud credentials; it configures
# cortexd, pairing identity and resource limits only.
set -euo pipefail
umask 077

SELF_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
REPO=$(CDPATH= cd -- "$SELF_DIR/.." && pwd)
DATA_DIR="${XCORE_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/project-x}"
PROFILE="$DATA_DIR/wizard.env"

say() { printf '%s\n' "$*"; }
die() { printf 'setup-wizard: %s\n' "$*" >&2; exit 1; }
ask() {
  local prompt=$1 default=${2:-} answer=""
  if [ -t 0 ]; then
    if [ -n "$default" ]; then
      read -r -p "$prompt [$default]: " answer || true
    else
      read -r -p "$prompt: " answer || true
    fi
  fi
  printf '%s' "${answer:-$default}"
}
ask_secret() {
  local prompt=$1 answer=""
  if [ -t 0 ]; then
    read -r -s -p "$prompt" answer || true
    echo
  else
    read -r answer || true
  fi
  printf '%s' "$answer"
}
yes_no() {
  local prompt=$1 default=${2:-n} answer
  answer=$(ask "$prompt (y/n)" "$default")
  case "$answer" in y|Y|yes|YES) return 0 ;; *) return 1 ;; esac
}

hardware_report() {
  say "Hardware detection (measured values; unavailable values are shown as unknown):"
  say "  CPU architecture: $(uname -m)"
  if command -v getprop >/dev/null 2>&1; then
    say "  Android version: $(getprop ro.build.version.release 2>/dev/null || echo unknown) (SDK $(getprop ro.build.version.sdk 2>/dev/null || echo unknown))"
    say "  Device: $(getprop ro.product.manufacturer 2>/dev/null || true) $(getprop ro.product.model 2>/dev/null || true)"
    say "  ABI list: $(getprop ro.product.cpu.abilist 2>/dev/null || echo unknown)"
  elif [ -r /etc/os-release ]; then
    say "  OS: $(. /etc/os-release 2>/dev/null; printf '%s' "${PRETTY_NAME:-unknown}")"
  else
    say "  OS: unknown"
  fi
  local mem_total mem_avail
  mem_total=$(awk '/^MemTotal:/ {print int($2/1024)}' /proc/meminfo 2>/dev/null || true)
  mem_avail=$(awk '/^MemAvailable:/ {print int($2/1024)}' /proc/meminfo 2>/dev/null || true)
  say "  RAM total / available: ${mem_total:-unknown} MB / ${mem_avail:-unknown} MB"
  local probe_dir="$HOME"
  [ -d "$DATA_DIR" ] && probe_dir="$DATA_DIR"
  local storage
  storage=$(df -Pm "$probe_dir" 2>/dev/null | awk 'NR==2 {printf "%s MB available of %s MB", $4, $2}' || true)
  say "  Storage: ${storage:-unknown}"
  if [ "$(id -u)" = "0" ]; then say "  Root: yes"; else say "  Root: no"; fi
  if [ -n "${PREFIX:-}" ] && [ -d "${PREFIX:-}" ]; then
    say "  Termux: yes ($PREFIX)"
  elif command -v termux-info >/dev/null 2>&1; then
    say "  Termux: yes"
  else
    say "  Termux: not detected"
  fi
  local net="unreachable"
  if command -v curl >/dev/null 2>&1; then
    if curl -fsS -o /dev/null --max-time 5 "https://www.gstatic.com/generate_204" 2>/dev/null; then
      net="reachable"
    fi
  fi
  say "  Network connectivity: $net"
}

write_profile() {
  mkdir -p "$DATA_DIR"
  chmod 700 "$DATA_DIR"
  local tmp="$DATA_DIR/.wizard.tmp"
  {
    printf '# Project X setup wizard profile. Private, mode 600. No API keys.\n'
    local line
    for line in "$@"; do
      printf '%s\n' "$line"
    done
  } >"$tmp"
  chmod 600 "$tmp"
  mv -f "$tmp" "$PROFILE"
}

append_env() {
  local file=$1 line=$2 key=$3
  [ -f "$file" ] || return 0
  {
    grep -v "^export ${key}=" "$file" || true
    printf '%s\n' "$line"
  } >"$file.tmp"
  chmod 600 "$file.tmp"
  mv -f "$file.tmp" "$file"
}

# Provider metadata: name, kind, endpoint, API style, models URL.
provider_meta() {
  case "$1" in
    1) PROVIDER_LABEL="Groq"; PROVIDER_KIND="groq"; PROVIDER_PROFILE="groq"
       PROVIDER_URL="https://api.groq.com/openai/v1/chat/completions"
       PROVIDER_MODELS="https://api.groq.com/openai/v1/models"; PROVIDER_STYLE="openai" ;;
    2) PROVIDER_LABEL="Gemini"; PROVIDER_KIND="gemini"; PROVIDER_PROFILE="google"
       PROVIDER_URL="https://generativelanguage.googleapis.com/v1beta/openai/chat/completions"
       PROVIDER_MODELS="https://generativelanguage.googleapis.com/v1beta/openai/models"; PROVIDER_STYLE="openai" ;;
    3) PROVIDER_LABEL="OpenRouter"; PROVIDER_KIND="openrouter"; PROVIDER_PROFILE="openrouter"
       PROVIDER_URL="https://openrouter.ai/api/v1/chat/completions"
       PROVIDER_MODELS="https://openrouter.ai/api/v1/models"; PROVIDER_STYLE="openai" ;;
    4) PROVIDER_LABEL="OpenAI"; PROVIDER_KIND="openai"; PROVIDER_PROFILE="openai"
       PROVIDER_URL="https://api.openai.com/v1/chat/completions"
       PROVIDER_MODELS="https://api.openai.com/v1/models"; PROVIDER_STYLE="openai" ;;
    5) PROVIDER_LABEL="Anthropic"; PROVIDER_KIND="anthropic"; PROVIDER_PROFILE="anthropic"
       PROVIDER_URL="https://api.anthropic.com/v1/messages"
       PROVIDER_MODELS="https://api.anthropic.com/v1/models"; PROVIDER_STYLE="anthropic" ;;
    6) PROVIDER_LABEL="Cerebras"; PROVIDER_KIND="cerebras"; PROVIDER_PROFILE="cerebras"
       PROVIDER_URL="https://api.cerebras.ai/v1/chat/completions"
       PROVIDER_MODELS="https://api.cerebras.ai/v1/models"; PROVIDER_STYLE="openai" ;;
    7) PROVIDER_LABEL="xAI"; PROVIDER_KIND="xai"; PROVIDER_PROFILE="xai"
       PROVIDER_URL="https://api.x.ai/v1/chat/completions"
       PROVIDER_MODELS="https://api.x.ai/v1/models"; PROVIDER_STYLE="openai" ;;
    8) PROVIDER_LABEL="Custom OpenAI-compatible"; PROVIDER_KIND="custom"; PROVIDER_PROFILE="custom"
       PROVIDER_URL=""; PROVIDER_MODELS=""; PROVIDER_STYLE="openai" ;;
    *) return 1 ;;
  esac
}

list_models() {
  local file=$1
  if command -v python3 >/dev/null 2>&1; then
    python3 - "$file" <<'PY' 2>/dev/null || true
import json, sys
try:
    data = json.load(open(sys.argv[1]))
    ids = [m["id"] for m in data.get("data", []) if isinstance(m, dict) and isinstance(m.get("id"), str)]
except Exception:
    sys.exit(0)
for name in ids[:40]:
    print(name)
PY
  else
    tr ',' '\n' <"$file" | sed -n 's/.*"id"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -40
  fi
}

primary_setup() {
  say ""
  hardware_report
  say ""
  say "Step 2 - Owner configuration"
  local owner assistant tz lang pin pin_confirm pin_hash
  owner=$(ask "Owner name" "${USER:-Owner}")
  assistant=$(ask "Assistant display name" "X")
  tz=$(ask "Timezone (IANA name, for example Asia/Kolkata)" "${TZ:-UTC}")
  lang=$(ask "Preferred language code" "en")
  say "Optional owner PIN for locally confirmed actions. Leave empty to skip."
  pin=$(ask_secret "Owner PIN (hidden, optional): ")
  if [ -n "$pin" ]; then
    pin_confirm=$(ask_secret "Repeat owner PIN: ")
    if [ "$pin" != "$pin_confirm" ]; then die "PINs did not match."; fi
    pin_hash=$(printf '%s' "$pin" | sha256sum | awk '{print $1}')
  else
    pin_hash=""
  fi
  pin=""; pin_confirm=""

  say ""
  say "Step 3 - AI provider configuration"
  say "Supported providers:"
  say "  1) Groq            5) Anthropic"
  say "  2) Gemini          6) Cerebras"
  say "  3) OpenRouter      7) xAI"
  say "  4) OpenAI          8) Custom OpenAI-compatible endpoint"
  say "  0) Skip AI configuration (offline rules, memory and reminders still work)"
  local choice key model=""
  choice=$(ask "Select a provider number" "0")
  local cloud_configured=0 test_authorized=0
  local embed_choice=""
  if [ "$choice" != "0" ] && [ -n "$choice" ]; then
    provider_meta "$choice" || die "Unknown provider number: $choice"
    if [ "$PROVIDER_KIND" = "custom" ]; then
      PROVIDER_URL=$(ask "Custom endpoint URL (https://.../v1/chat/completions or loopback http://127.0.0.1:PORT/...)" "")
      [ -n "$PROVIDER_URL" ] || die "A custom endpoint URL is required."
      PROVIDER_MODELS="${PROVIDER_URL%/chat/completions}/models"
    fi
    key=$(ask_secret "$PROVIDER_LABEL API key (hidden, never printed or saved in git): ")
    key=${key//[[:space:]]/}
    if [ -z "$key" ]; then
      say "No key entered. Skipping AI provider configuration."
    else
      local tmp code
      tmp=$(mktemp)
      if [ "$PROVIDER_STYLE" = "anthropic" ]; then
        code=$(printf 'header = "x-api-key: %s"\nheader = "anthropic-version: 2023-06-01"\n' "$key" |
          curl -sS --max-time 15 -K - -o "$tmp" -w '%{http_code}' "$PROVIDER_MODELS" 2>/dev/null || true)
      else
        code=$(printf 'header = "Authorization: Bearer %s"\n' "$key" |
          curl -sS --max-time 15 -K - -o "$tmp" -w '%{http_code}' "$PROVIDER_MODELS" 2>/dev/null || true)
      fi
      if [ "$code" = "200" ]; then
        local models=()
        while IFS= read -r line; do
          [ -n "$line" ] && models+=("$line")
        done < <(list_models "$tmp")
        rm -f "$tmp"
        if [ "${#models[@]}" -gt 0 ]; then
          say "Discovered ${#models[@]} models. First ${#models[@]} shown (up to 15):"
          local i
          for i in $(seq 0 $(( ${#models[@]} < 15 ? ${#models[@]} - 1 : 14 ))); do
            say "  $((i + 1))) ${models[$i]}"
          done
          local pick
          pick=$(ask "Model number, or paste a manual model ID, or leave empty to cancel" "")
          if [[ "$pick" =~ ^[0-9]+$ ]] && [ "$pick" -ge 1 ] && [ "$pick" -le "${#models[@]}" ]; then
            model="${models[$((pick - 1))]}"
          else
            model="$pick"
          fi
        else
          say "Model discovery returned an empty list. Enter the model ID manually."
          model=$(ask "Model ID" "")
        fi
      else
        rm -f "$tmp"
        if [ "$code" = "401" ] || [ "$code" = "403" ]; then
          say "$PROVIDER_LABEL rejected that key (HTTP $code). AI configuration skipped."
          key=""
        else
          say "Could not verify the key or discover models now (HTTP ${code:-no response})."
          model=$(ask "Model ID (manual entry)" "")
        fi
      fi
      if [ -n "$key" ] && [ -n "$model" ]; then
        cloud_configured=1
        say "Connection check: authentication and model discovery use the models endpoint only."
        say "An optional inference test sends one tiny synthetic prompt and may use provider quota or credit."
        if yes_no "Send the synthetic inference and streaming test now?" "n"; then
          test_authorized=1
        else
          test_authorized=0
        fi
        say "Optional spending limits are stored in provider limits (0 means unlimited). These apply to the legacy env profile as daily token / cost / per-call caps."
        local tok mic call
        tok=$(ask "Daily token limit (0 = unlimited)" "50000")
        mic=$(ask "Daily cost limit in micro-units of account currency (0 = unlimited; 1000000 = 1 unit)" "2000000")
        call=$(ask "Per-call cost limit in micro-units (0 = unlimited)" "250000")
        export XCORE_CLOUD_TOKENS="$tok" XCORE_CLOUD_MICROS="$mic" XCORE_CLOUD_CALL_MICROS="$call" JARVIS_CLOUD_TOKENS="$tok" JARVIS_CLOUD_MICROS="$mic" JARVIS_CLOUD_CALL_MICROS="$call"
      fi
    fi
  else
    say "AI configuration skipped. You can add providers later in the dashboard or with xcore setup."
  fi

  say ""
  say "Step 4 - Intelligence configuration"
  local overrides=() role_value
  if [ "$cloud_configured" = "1" ]; then
    if yes_no "Use one model ($model) for all compatible tasks?" "y"; then
      say "One default model will be used. Individual model overrides are optional."
    else
      say "Enter an optional override per role. Leave empty to use $model."
      local role
      for role in conversation reasoning tools coding; do
        role_value=$(ask "Model for $role" "")
        if [ -n "$role_value" ]; then
          overrides+=("JARVIS_CLOUD_MODEL_${role^^}|$role_value")
        fi
      done
    fi
    say "Embeddings use the existing optional embedding provider (offline or cloud) configured in the next steps."
    say "Agents and workflows follow the same provider manager; agent-specific overrides can be set in the dashboard later."
  fi

  say ""
  say "Step 5/6 - Integrations, startup and service setup"
  say "The existing guided setup now collects Telegram, dashboard (Supabase), backup, embeddings, voice, MCP, Google and LAN settings, then writes startup scripts."
  if [ "$cloud_configured" = "1" ]; then
    export XCORE_CLOUD_KIND="$PROVIDER_KIND" XCORE_CLOUD_KEY="$key" XCORE_CLOUD_MODEL="$model"
    if [ "$PROVIDER_KIND" = "custom" ]; then export XCORE_CLOUD_URL="$PROVIDER_URL"; fi
  fi
  export XCORE_DASHBOARD_START="${XCORE_DASHBOARD_START:-0}"
  local profile_lines=(
    "export XCORE_OWNER_NAME=$(printf '%q' "$owner")"
    "export XCORE_ASSISTANT_NAME=$(printf '%q' "$assistant")"
    "export XCORE_TIMEZONE=$(printf '%q' "$tz")"
    "export XCORE_LANGUAGE=$(printf '%q' "$lang")"
  )
  [ -n "$pin_hash" ] && profile_lines+=("export XCORE_OWNER_PIN_SHA256=$pin_hash")

  if [ -f "$REPO/xcore.sh" ]; then
    bash "$REPO/xcore.sh" setup || die "Primary setup did not finish."
  else
    say "xcore.sh is not present in this package. Run the packaged install.sh first, then re-run the wizard."
  fi
  write_profile "${profile_lines[@]}"
  if [ -f "$DATA_DIR/env.sh" ]; then
    append_env "$DATA_DIR/env.sh" "export XCORE_OWNER_NAME=$(printf '%q' "$owner")" "XCORE_OWNER_NAME"
    append_env "$DATA_DIR/env.sh" "export XCORE_ASSISTANT_NAME=$(printf '%q' "$assistant")" "XCORE_ASSISTANT_NAME"
    append_env "$DATA_DIR/env.sh" "export XCORE_TIMEZONE=$(printf '%q' "$tz")" "XCORE_TIMEZONE"
    append_env "$DATA_DIR/env.sh" "export XCORE_LANGUAGE=$(printf '%q' "$lang")" "XCORE_LANGUAGE"
    local item rname rmodel
    for item in "${overrides[@]:-}"; do
      [ -n "$item" ] || continue
      rname=${item%%|*}; rmodel=${item#*|}
      append_env "$DATA_DIR/env.sh" "export ${rname}=$(printf '%q' "$rmodel")" "$rname"
    done
  fi

  # Optional supported automatic startup on Linux (systemd user service).
  if [ "$(uname -s)" = "Linux" ] && command -v systemctl >/dev/null 2>&1 && [ -d "$HOME/.config" -o -w "$HOME" ]; then
    if yes_no "Install a systemd user service for automatic startup on this Linux host?" "n"; then
      local unit_dir="$HOME/.config/systemd/user"
      mkdir -p "$unit_dir"
      cat >"$unit_dir/xcore.service" <<UNIT
[Unit]
Description=Project X Core gateway
After=network-online.target
Wants=network-online.target

[Service]
Type=forking
Environment=XCORE_HOME=$DATA_DIR
ExecStart=/usr/bin/env bash $REPO/xcore.sh start
ExecStop=/usr/bin/env bash $REPO/xcore.sh stop
Restart=on-failure
RestartSec=10

[Install]
WantedBy=default.target
UNIT
      systemctl --user daemon-reload 2>/dev/null || true
      systemctl --user enable xcore.service 2>/dev/null || say "Enable it with: systemctl --user enable --now xcore.service"
      say "Startup service written: $unit_dir/xcore.service"
    fi
  elif [ -f "${REPO}/boot.sh" ] || [ -x "${REPO}/scripts/cortex-android-install.sh" ]; then
    say "Android startup uses the installed Magisk boot service (service.d). Check it after reboot."
  fi

  say ""
  say "Step 7 - Verification"
  say "Configured, verified, unavailable and skipped results:"
  load_env_optional() { set -a; [ -f "$DATA_DIR/env.sh" ] && . "$DATA_DIR/env.sh"; set +a; }
  load_env_optional || true
  if [ -x "$REPO/xcore.sh" ] || [ -f "$REPO/xcore.sh" ]; then
    bash "$REPO/xcore.sh" doctor || say "Doctor reported issues; review the output above."
  fi
  local verify_args=()
  if [ "$cloud_configured" = "1" ]; then
    if [ "$test_authorized" = "1" ]; then
      verify_args=(--authorize)
      say "Running authorized synthetic provider checks (conversation, JSON, tools, streaming)."
    else
      say "Running non-billable provider checks (authentication and model discovery). Live inference checks are skipped."
    fi
    if [ -f "$REPO/xcore.sh" ]; then
      bash "$REPO/xcore.sh" verify-cloud "${verify_args[@]}" || say "Cloud verification reported an issue or could not run."
    fi
  else
    say "AI provider: skipped by owner. Offline deterministic mode remains available."
  fi
  say ""
  say "Primary setup finished. Owner profile: $PROFILE"
  say "Next: open the dashboard (xcore dashboard) or chat with: xcore"
}

secondary_setup() {
  say ""
  hardware_report
  say ""
  say "X Cortex setup (Secondary). Cloud provider credentials are never requested on this device."
  local device name addr bind reserve heavy depth agent_mode tick storage identity
  name=$(ask "Device name" "X Cortex")
  addr=$(getprop ro.product.model 2>/dev/null || hostname 2>/dev/null || echo "A10")
  device="$name ($addr)"
  local primary primary_addr
  primary=$(ask "Primary X Core private address (host:port for peer inference, for example 100.64.0.5:9844)" "")
  if [ -n "$primary" ] && [[ ! "$primary" =~ ^[A-Za-z0-9._:-]+$ ]]; then die "Use host:port with letters, digits, dots, dashes or colons."; fi
  bind=$(ask "Cortex listen address on this device (private LAN or Tailscale, port 9844)" "0.0.0.0:9844")
  storage=$(ask "Storage directory" "/data/adb/jarvis-cortex")
  identity=$(ask "Identity directory (node.der, key.der, peer.der)" "$storage/state")
  reserve=$(ask "Resource profile: RAM reserve in MB for the primary OS and Core" "350")
  heavy=$(ask "Maximum heavy agent concurrency (1 or 2)" "1")
  depth=$(ask "Knowledge graph expansion depth" "2")
  agent_mode=$(ask "Agent execution mode (cloud = peer inference through X Core, deterministic = local only)" "cloud")
  tick=$(ask "Workflow and proactive tick interval in seconds" "60")
  [[ "$reserve" =~ ^[0-9]+$ ]] || die "Reserve must be a number."
  [[ "$heavy" =~ ^[12]$ ]] || die "Heavy concurrency must be 1 or 2."
  [[ "$depth" =~ ^[0-9]+$ ]] || die "Graph depth must be a number."
  case "$agent_mode" in cloud|deterministic) ;; *) die "Agent mode must be cloud or deterministic." ;; esac

  mkdir -p "$storage/state" "$identity"
  chmod 700 "$storage" "$storage/state" "$identity"
  # Generate the local mutual-TLS identity if none exists. Never overwrite.
  if command -v openssl >/dev/null 2>&1; then
    if [ ! -f "$identity/node.der" ] || [ ! -f "$identity/key.der" ]; then
      local keypem
      keypem=$(mktemp)
      openssl req -x509 -newkey ed25519 -nodes -subj /CN=jarvis.local \
        -addext subjectAltName=DNS:jarvis.local \
        -addext basicConstraints=critical,CA:FALSE \
        -keyout "$keypem" -outform DER -out "$identity/node.der" 2>/dev/null
      openssl pkcs8 -topk8 -nocrypt -in "$keypem" -outform DER -out "$identity/key.der" 2>/dev/null
      rm -f "$keypem"
      chmod 600 "$identity/node.der" "$identity/key.der"
      say "Generated this device identity: $identity/node.der and key.der (mode 600)."
    else
      say "Keeping existing device identity in $identity."
    fi
    if [ ! -f "$identity/peer.der" ] && [ -t 0 ]; then
      local peerpath
      peerpath=$(ask "Path to primary X Core node.der (leave empty to exchange certificates later)" "")
      if [ -n "$peerpath" ] && [ -f "$peerpath" ]; then
        cp "$peerpath" "$identity/peer.der"
        chmod 600 "$identity/peer.der"
        say "Pinned primary certificate as $identity/peer.der."
      fi
    fi
    if [ -f "$identity/node.der" ]; then
      say "Local certificate fingerprint (SHA-256): $(sha256sum "$identity/node.der" | awk '{print $1}')"
    fi
  else
    say "openssl is not installed. Generate node.der/key.der on a trusted host and copy them with mode 600."
  fi

  local envfile="$storage/cortex.env"
  cat >"$envfile" <<ENV
# Project X Cortex (Device B) environment. Mode 600. No cloud credentials.
CORTEX_MODE=cortex
CORTEX_DEVICE_NAME=$(printf '%q' "$device")
CORTEX_ADDR=$bind
CORTEX_DB=$storage/state/cortex.db
CORTEX_GRAPH=$storage/state/graph.db
CORTEX_MAIN=$storage/state/main.db
CORTEX_IDENTITY_DIR=$identity
CORTEX_RESERVE_MB=$reserve
CORTEX_HEAVY_CONCURRENCY=$heavy
CORTEX_GRAPH_DEPTH=$depth
CORTEX_AGENT_MODE=$agent_mode
CORTEX_TICK_SECONDS=$tick
ENV
  if [ -n "$primary" ]; then
    printf 'CORTEX_INFERENCE_PEER=%s\nCORTEX_INFERENCE_DIR=%s\n' "$primary" "$identity" >>"$envfile"
  fi
  chmod 600 "$envfile"
  say "Cortex environment written: $envfile"

  # Optional install on rooted Android if cortexd is present.
  local cortex_bin=""
  for candidate in "$REPO/cortexd" "$REPO/../cortexd" "$storage/cortexd"; do
    if [ -x "$candidate" ]; then cortex_bin="$candidate"; break; fi
  done
  if [ "$(id -u)" = "0" ] && [ -n "$cortex_bin" ] && [ -f "$REPO/scripts/cortex-android-install.sh" ]; then
    if yes_no "Install cortexd and the boot service now as root?" "y"; then
      CORTEX_PREFIX="$storage" CORTEX_ADDR="$bind" CORTEX_BIN="$cortex_bin" sh "$REPO/scripts/cortex-android-install.sh" install || say "Cortex install script reported an issue."
      # Keep the wizard-provided env values.
      if [ -f "$storage/cortex.env" ]; then
        grep -vE '^(CORTEX_DEVICE_NAME|CORTEX_IDENTITY_DIR|CORTEX_RESERVE_MB|CORTEX_HEAVY_CONCURRENCY|CORTEX_GRAPH_DEPTH|CORTEX_AGENT_MODE|CORTEX_TICK_SECONDS|CORTEX_INFERENCE_PEER|CORTEX_INFERENCE_DIR)=' "$storage/cortex.env" >"$storage/cortex.env.tmp" || true
        sed -n '/^CORTEX_DEVICE_NAME=/p;/^CORTEX_IDENTITY_DIR=/p;/^CORTEX_RESERVE_MB=/p;/^CORTEX_HEAVY_CONCURRENCY=/p;/^CORTEX_GRAPH_DEPTH=/p;/^CORTEX_AGENT_MODE=/p;/^CORTEX_TICK_SECONDS=/p;/^CORTEX_INFERENCE_PEER=/p;/^CORTEX_INFERENCE_DIR=/p' "$envfile" >>"$storage/cortex.env.tmp"
        chmod 600 "$storage/cortex.env.tmp"
        mv -f "$storage/cortex.env.tmp" "$storage/cortex.env"
      fi
    fi
  else
    say "No rooted install performed. When ready, run: CORTEX_BIN=<path>/cortexd sh scripts/cortex-android-install.sh"
  fi

  say ""
  say "Connectivity and pairing check"
  if [ -x "$REPO/cortexd" ] || command -v cortexd >/dev/null 2>&1; then
    local bin
    bin="$REPO/cortexd"; [ -x "$bin" ] || bin=$(command -v cortexd)
    if [ -f "$identity/peer.der" ] && [ -n "$primary" ]; then
      "$bin" nodes test "$primary" || say "Connectivity test failed. Check private network, port, peer.der and CORTEX_ADDR."
    else
      say "Connectivity test skipped: pair both devices first (peer.der and primary address are required)."
    fi
  else
    say "Connectivity test skipped: cortexd binary is not present in this folder."
  fi
  say ""
  say "Pairing checklist:"
  say "  1. Copy $identity/node.der from this device to X Core as peer.der in its identity directory (mode 600)."
  say "  2. Copy X Core's node.der to $identity/peer.der here (mode 600)."
  if [ -n "$primary" ]; then
    say "  3. On X Core set CORTEX_PEER_ADDR=<this-device-private-ip>:9844 and restart the gateway."
  else
    say "  3. Re-run this wizard or set CORTEX_INFERENCE_PEER on this device when the primary address is known."
  fi
  say "  4. On X Core run: xcore nodes test   (runs diagnostics and pairing checks)."
  say "  5. Use home Wi-Fi LAN or private Tailscale addresses only. Do not enable Tailscale Funnel."
  say "Secondary setup finished. No cloud credentials were requested or stored."
}

say "Project X setup wizard"
say ""
say "Select the device role first:"
say "  1) X Core - Primary"
say "  2) X Cortex - Secondary"
role_choice="${XCORE_ROLE:-}"
if [ -z "$role_choice" ]; then role_choice=$(ask "Device role (1 or 2)" ""); fi
case "$role_choice" in
  1|primary|core|"X Core"|"x core") primary_setup ;;
  2|secondary|cortex|"X Cortex"|"x cortex") secondary_setup ;;
  *) die "Choose 1 for X Core (Primary) or 2 for X Cortex (Secondary)." ;;
esac
