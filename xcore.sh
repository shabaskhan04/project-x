#!/usr/bin/env bash
# Project-X one-command setup and launcher for Linux.
#
#   bash xcore.sh           set up on first run, then open X
#   bash xcore.sh setup     change cloud, Telegram or dashboard settings
#   xcore                   open X (command installed by setup)
#   xcore status            pass a command to the jarvis CLI
#   xcore stop | restart    stop or restart the background gateway
#   xcore dashboard         start or stop the local dashboard
#
# Setup asks for the cloud provider key (Groq by default; Gemini, OpenRouter,
# Cerebras, OpenAI, Anthropic, xAI or a custom endpoint with XCORE_CLOUD_KIND), Telegram bot
# token and Supabase dashboard settings. No local model file is required.
# Press Enter to stay offline and add services later with xcore setup.
# Settings and the API key live outside the repository, in a private file.
set -euo pipefail
umask 077

SELF_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
SELF="$SELF_DIR/$(basename -- "$0")"
REPO="$SELF_DIR"
DATA_DIR="${XCORE_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/project-x}"
ENV_FILE="$DATA_DIR/env.sh"
LOG_FILE="$DATA_DIR/gateway.log"
PID_FILE="$DATA_DIR/gateway.pid"
DASH_DIR="$REPO/dashboard"
DASH_ENV="$DASH_DIR/.env.local"
DASH_LOG="$DATA_DIR/dashboard.log"
DASH_PID="$DATA_DIR/dashboard.pid"
BIN_DIR="$HOME/.local/bin"
LAUNCHER="$BIN_DIR/xcore"
if [[ -f $REPO/r1.bash ]]; then
  # shellcheck source=tools/standalone/r1.bash
  source "$REPO/r1.bash"
  LAUNCHER="$BIN_DIR/xcore-r1"
fi
if [ -x "$REPO/jarvis" ] && [ ! -f "$REPO/Cargo.toml" ]; then
  JARVIS="$REPO/jarvis"
else
  JARVIS="$REPO/target/debug/jarvis"
fi
GROQ_KEY=""
GROQ_MODEL=""
CLOUD_KIND="groq"
CLOUD_PROFILE="groq"
CLOUD_URL=""
BOT_TOKEN=""
SUPABASE_URL=""
SUPABASE_ANON_KEY=""
OWNER_ID=""
GATEWAY_PUBLIC_URL=""
DASH_CLEAR=0
EMBED_MODEL=""
EMBED_PORT=""
EMBED_URL=""
EMBED_MODEL_NAME="bge-small-en-v1.5"
VOICE_MODEL=""
VOICE_INPUT=""
VOICE_MIC=""
VOICE_KEY=""
VOICE_BUTTON=""
VOICE_REPLY=""
MCP_CONFIG=""
GOOGLE_ID=""
GOOGLE_SECRET=""
LAN_ADDR=""
SUPA_TOKEN=""
DEVICE_ID=""
RECOVERY=""
MAIL_KEY=""
REQUIRED_MISSING=()
PROBE_A="https://www.gstatic.com/generate_204"
PROBE_B="https://connectivitycheck.gstatic.com/generate_204"
DEFAULT_MODEL="llama-3.3-70b-versatile"

say() { printf '%s\n' "$*"; }
die() { printf 'xcore: %s\n' "$*" >&2; exit 1; }

ensure_cargo() {
  if ! command -v cargo >/dev/null 2>&1 && [ -f "$HOME/.cargo/env" ]; then
    # shellcheck disable=SC1091
    . "$HOME/.cargo/env"
  fi
  if command -v cargo >/dev/null 2>&1; then
    return 0
  fi
  local installer=""
  if [ -f "$REPO/scripts/setup-linux.sh" ] && command -v apt-get >/dev/null 2>&1; then
    installer="$REPO/scripts/setup-linux.sh"
  elif [ -f "$REPO/scripts/setup-arch.sh" ] && command -v pacman >/dev/null 2>&1; then
    installer="$REPO/scripts/setup-arch.sh"
  fi
  if [ -n "$installer" ] && [ -t 0 ] && [ -z "${XCORE_GROQ_KEY:-}" ]; then
    local answer=""
    read -r -p "Rust is missing. Install the Linux tools now with $(basename "$installer")? [Y/n] " answer
    case "$answer" in
      "" | y | Y | yes | YES) bash "$installer" ;;
      *) die "Run 'bash $installer' first, then run this script again." ;;
    esac
    if [ -f "$HOME/.cargo/env" ]; then
      # shellcheck disable=SC1091
      . "$HOME/.cargo/env"
    fi
  fi
  command -v cargo >/dev/null 2>&1 || die "Rust is not installed. Run 'bash scripts/setup-linux.sh' (or scripts/setup-arch.sh) first."
}

needs_build() {
  [ -x "$JARVIS" ] || return 0
  if [ ! -f "$REPO/Cargo.toml" ]; then
    return 1
  fi
  [ -n "$(find "$REPO/crates" -name '*.rs' -newer "$JARVIS" -print -quit 2>/dev/null)" ]
}

build_jarvis() {
  if [ -x "$JARVIS" ] && [ ! -f "$REPO/Cargo.toml" ]; then
    [ -x "$JARVIS" ] || die "Prebuilt gateway is missing: $JARVIS"
    return 0
  fi
  ensure_cargo
  say "== Building the gateway =="
  (cd "$REPO" && cargo build --locked -p jarvis-gateway --bin jarvis)
  [ -x "$JARVIS" ] || die "Build did not produce $JARVIS"
  # Mark the built binary newer than the sources so later commands do not
  # print the build banner again when cargo has nothing to rebuild.
  touch "$JARVIS"
}

# Pick an available Groq chat model when the API is reachable.
pick_model() {
  local tmp=$1
  if [ -n "${XCORE_GROQ_MODEL:-}" ]; then
    printf '%s' "$XCORE_GROQ_MODEL"
    return 0
  fi
  python3 - "$tmp" <<'PY' 2>/dev/null || true
import json, sys
try:
    data = json.load(open(sys.argv[1]))
    ids = [m["id"] for m in data.get("data", []) if isinstance(m, dict) and isinstance(m.get("id"), str)]
except Exception:
    sys.exit(1)
for name in ["llama-3.3-70b-versatile", "openai/gpt-oss-120b", "openai/gpt-oss-20b", "llama-3.1-8b-instant"]:
    if name in ids:
        print(name)
        sys.exit(0)
skip = ("whisper", "tts", "guard", "embed", "vision", "playai")
for name in sorted(ids):
    if not any(word in name.lower() for word in skip):
        print(name)
        sys.exit(0)
sys.exit(1)
PY
}

add_missing() {
  local item=$1 existing
  if [ "${#REQUIRED_MISSING[@]}" -gt 0 ]; then
    for existing in "${REQUIRED_MISSING[@]}"; do
      [ "$existing" = "$item" ] && return 0
    done
  fi
  REQUIRED_MISSING+=("$item")
}

llama_server_bin() {
  local candidate
  for candidate in "${LLAMA_SERVER:-}" "$SELF_DIR/llama-server" "$REPO/llama-server" "$SELF_DIR/bin/llama-server" "$REPO/bin/llama-server"; do
    if [ -n "$candidate" ] && [ -x "$candidate" ]; then
      printf '%s' "$candidate"
      return 0
    fi
  done
  command -v llama-server 2>/dev/null || return 1
}

random_b64url() {
  if command -v python3 >/dev/null 2>&1; then
    python3 -c 'import base64,secrets;print(base64.urlsafe_b64encode(secrets.token_bytes(32)).decode().rstrip("="))'
  elif command -v openssl >/dev/null 2>&1; then
    openssl rand -base64 32 | tr '+/' '-_' | tr -d '=\n'
  else
    head -c 32 /dev/urandom | base64 | tr '+/' '-_' | tr -d '=\n'
  fi
}

random_uuid() {
  if [ -r /proc/sys/kernel/random/uuid ]; then
    cat /proc/sys/kernel/random/uuid
  elif command -v python3 >/dev/null 2>&1; then
    python3 -c 'import uuid;print(uuid.uuid4())'
  else
    printf '%s-%s-4%s-a%s-%s' "$(head -c 4 /dev/urandom | od -An -tx1 | tr -d ' \n')" "$(head -c 2 /dev/urandom | od -An -tx1 | tr -d ' \n')" "$(head -c 2 /dev/urandom | od -An -tx1 | tr -d ' \n')" "$(head -c 2 /dev/urandom | od -An -tx1 | tr -d ' \n')" "$(head -c 6 /dev/urandom | od -An -tx1 | tr -d ' \n')"
  fi
}

valid_private_ipv4() {
  local ip=$1 o1 o2 o3 o4 o
  [[ $ip =~ ^([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})\.([0-9]{1,3})$ ]] || return 1
  o1=${BASH_REMATCH[1]}
  o2=${BASH_REMATCH[2]}
  o3=${BASH_REMATCH[3]}
  o4=${BASH_REMATCH[4]}
  for o in "$o1" "$o2" "$o3" "$o4"; do
    [ "$((10#$o))" -le 255 ] || return 1
  done
  [ "$((10#$o1))" -eq 10 ] && return 0
  [ "$((10#$o1))" -eq 192 ] && [ "$((10#$o2))" -eq 168 ] && return 0
  [ "$((10#$o1))" -eq 172 ] && [ "$((10#$o2))" -ge 16 ] && [ "$((10#$o2))" -le 31 ] && return 0
  return 1
}

mcp_usable_servers() {
  local file=$1
  command -v python3 >/dev/null 2>&1 || return 1
  python3 - "$file" <<'PY'
import json, os, sys
path = sys.argv[1]
try:
    data = json.load(open(path))
except Exception:
    sys.exit(1)
if not isinstance(data, dict):
    sys.exit(1)
allowed = set("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789@._-")
valid_name = lambda s: isinstance(s, str) and 1 <= len(s) <= 100 and all(c in allowed for c in s)
out = []
for name, cfg in data.items():
    if not valid_name(name) or not isinstance(cfg, dict) or cfg.get("enabled") is not True:
        continue
    tools = cfg.get("tools")
    has_tool = False
    if isinstance(tools, dict):
        for tname, pol in tools.items():
            if not valid_name(tname) or tname == "vault_get":
                continue
            if isinstance(pol, dict) and pol.get("risk") in ("read", "write", "destructive", "spend"):
                has_tool = True
    if not has_tool:
        continue
    if "url" in cfg:
        url, probe = cfg.get("url"), cfg.get("probe")
        if not isinstance(url, str) or not url.startswith("https://") or "@" in url:
            continue
        if not isinstance(probe, str) or not probe.startswith("https://"):
            continue
        out.append(name)
    elif "command" in cfg:
        cmd = cfg.get("command")
        if not isinstance(cmd, str) or not cmd.startswith("/"):
            continue
        if not (os.path.isfile(cmd) and os.access(cmd, os.X_OK)):
            continue
        out.append(name)
print("\n".join(out))
sys.exit(0 if out else 1)
PY
}

mcp_usable() {
  mcp_usable_servers "$1" >/dev/null 2>&1
}

google_connected() {
  local out=$1
  if command -v python3 >/dev/null 2>&1; then
    printf '%s' "$out" | python3 -c '
import json, sys
try:
    data = json.load(sys.stdin)
except Exception:
    sys.exit(1)
items = data.get("items") if isinstance(data, dict) else None
ok = isinstance(items, list) and any(
    isinstance(a, dict)
    and a.get("id") not in (None, 0, "")
    and a.get("email")
    and a.get("revoked") is False
    and a.get("has_refresh") is True
    for a in items
)
sys.exit(0 if ok else 1)'
  else
    printf '%s' "$out" | grep -Eq '"has_refresh"[[:space:]]*:[[:space:]]*true' &&
      printf '%s' "$out" | grep -Eq '"revoked"[[:space:]]*:[[:space:]]*false'
  fi
}

nodes_present() {
  local out=$1
  if command -v python3 >/dev/null 2>&1; then
    printf '%s' "$out" | python3 -c '
import json, sys
try:
    data = json.load(sys.stdin)
except Exception:
    sys.exit(1)
items = data.get("items") if isinstance(data, dict) else None
ok = isinstance(items, list) and any(isinstance(n, str) and n.strip() for n in items)
sys.exit(0 if ok else 1)'
  else
    printf '%s' "$out" | grep -Eq '"items"[[:space:]]*:[[:space:]]*\[[[:space:]]*"'
  fi
}

telegram_ok() {
  local token=$1 tmp code ok=1
  command -v curl >/dev/null 2>&1 || return 1
  [[ "$token" =~ ^[0-9]+:[A-Za-z0-9_-]+$ ]] || return 1
  tmp=$(mktemp)
  code=$(printf 'url = "https://api.telegram.org/bot%s/getMe"\n' "$token" |
    curl -sS --max-time 10 -K - -o "$tmp" -w '%{http_code}' 2>/dev/null || true)
  if [ "$code" = "200" ] && grep -Eq '"ok"[[:space:]]*:[[:space:]]*true' "$tmp"; then
    ok=0
  fi
  rm -f "$tmp"
  return "$ok"
}

supabase_ok() {
  local url=$1 key=$2 tmp code
  command -v curl >/dev/null 2>&1 || return 1
  [[ "$key" =~ ^[A-Za-z0-9_.-]+$ ]] || return 1
  tmp=$(mktemp)
  code=$(printf 'header = "apikey: %s"\n' "$key" |
    curl -sS --max-time 10 -K - -o "$tmp" -w '%{http_code}' "$url/auth/v1/settings" 2>/dev/null || true)
  rm -f "$tmp"
  [ "$code" = "200" ]
}

backup_owner_ok() {
  local url=$1 key=$2 token=$3 tmp code ok=1
  command -v curl >/dev/null 2>&1 || return 1
  [[ "$key" =~ ^[A-Za-z0-9_.-]+$ ]] || return 1
  [[ "$token" =~ ^[A-Za-z0-9._~+/=-]+$ ]] || return 1
  tmp=$(mktemp)
  code=$(printf 'header = "apikey: %s"\nheader = "Authorization: Bearer %s"\nheader = "Content-Type: application/json"\ndata = "{}"\n' "$key" "$token" |
    curl -sS --max-time 15 -K - -X POST -o "$tmp" -w '%{http_code}' "$url/rest/v1/rpc/backup_owner" 2>/dev/null || true)
  if [ "$code" = "200" ]; then
    if command -v python3 >/dev/null 2>&1; then
      if python3 - "$tmp" <<'PY'
import json, re, sys
try:
    v = json.load(open(sys.argv[1]))
except Exception:
    sys.exit(1)
sys.exit(0 if isinstance(v, str) and re.fullmatch(r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}", v) else 1)
PY
      then
        ok=0
      fi
    elif grep -Eq '"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}"' "$tmp"; then
      ok=0
    fi
  fi
  rm -f "$tmp"
  return "$ok"
}

lan_on_interface() {
  local ip=$1
  if command -v ip >/dev/null 2>&1; then
    ip -4 -o addr show 2>/dev/null | grep -Fq " $ip/"
  elif command -v hostname >/dev/null 2>&1; then
    hostname -I 2>/dev/null | tr ' ' '\n' | grep -Fxq "$ip"
  else
    return 1
  fi
}

run_quiet() {
  if command -v timeout >/dev/null 2>&1; then
    timeout 5 "$@" >/dev/null 2>&1
  else
    "$@" >/dev/null 2>&1
  fi
}

voice_tools_ok() {
  local b
  for b in whisper-cli ffmpeg espeak-ng; do
    command -v "$b" >/dev/null 2>&1 || return 1
  done
  run_quiet whisper-cli --help || run_quiet whisper-cli -h || return 1
  run_quiet ffmpeg -version || return 1
  run_quiet espeak-ng --version || return 1
  return 0
}

ask_key() {
  local key="" model="" tmp="" code="" label="Groq" profile="groq"
  local kind="${XCORE_CLOUD_KIND:-${CLOUD_KIND:-${JARVIS_CLOUD_PROFILE:-groq}}}"
  case "$kind" in google|"gemini") kind="gemini";; esac
  case "$kind" in groq|"gemini"|openrouter|cerebras|openai|anthropic|xai|custom) ;; *)
    say "Unknown cloud provider kind: $kind. Supported: groq, gemini, openrouter, cerebras, openai, anthropic, xai, custom."
    kind="groq"
    ;;
  esac
  local current="${JARVIS_CLOUD_KEY:-}" current_model="${JARVIS_CLOUD_MODEL:-}"
  local models_url="" default_model="" custom_url="${XCORE_CLOUD_URL:-${CLOUD_URL:-}}"
  case "$kind" in
    groq) label="Groq"; profile="groq"; models_url="https://api.groq.com/openai/v1/models"; default_model="$DEFAULT_MODEL" ;;
    gemini) label="Gemini"; profile="google"; models_url="https://generativelanguage.googleapis.com/v1beta/openai/models" ;;
    openrouter) label="OpenRouter"; profile="openrouter"; models_url="https://openrouter.ai/api/v1/models" ;;
    cerebras) label="Cerebras"; profile="cerebras"; models_url="https://api.cerebras.ai/v1/models"; default_model="gpt-oss-120b" ;;
    openai) label="OpenAI"; profile="openai"; models_url="https://api.openai.com/v1/models" ;;
    anthropic) label="Anthropic"; profile="anthropic"; models_url="https://api.anthropic.com/v1/models" ;;
    xai) label="xAI"; profile="xai"; models_url="https://api.x.ai/v1/models" ;;
    custom) label="Custom"; profile="custom"
      if [ -z "$custom_url" ]; then
        say "Custom provider needs XCORE_CLOUD_URL (https://.../v1/chat/completions)."
        GROQ_KEY=""; GROQ_MODEL=""; return 0
      fi
      models_url="${custom_url%/chat/completions}/models" ;;
  esac
  if [ -n "${XCORE_CLOUD_MODEL:-}" ]; then default_model="${XCORE_CLOUD_MODEL}"; fi
  while true; do
    if [ -n "${XCORE_CLOUD_KEY:-}" ]; then
      key="$XCORE_CLOUD_KEY"
    elif [ -n "${XCORE_GROQ_KEY:-}" ]; then
      key="$XCORE_GROQ_KEY"
    elif [ -t 0 ]; then
      if [ -n "$current" ]; then
        read -r -s -p "$label API key (hidden, Enter keeps saved key, type 'off' to disable): " key
      else
        read -r -s -p "$label API key (hidden, press Enter to stay offline): " key
      fi
      echo
    else
      read -r key || true
    fi
    key=${key//[[:space:]]/}
    if [ -z "$key" ] && [ -n "$current" ]; then
      GROQ_KEY="$current"
      GROQ_MODEL="${current_model:-$default_model}"
      CLOUD_KIND="$kind"; CLOUD_PROFILE="$profile"; CLOUD_URL="$custom_url"
      say "Keeping the saved $label key. Model: $GROQ_MODEL"
      return 0
    fi
    if [ "$key" = "off" ] || [ "$key" = "OFF" ] || [ "$key" = none ]; then
      key=""
    fi
    if [ -z "$key" ]; then
      GROQ_KEY=""
      GROQ_MODEL=""
      CLOUD_KIND="$kind"; CLOUD_PROFILE="$profile"; CLOUD_URL="$custom_url"
      say "Cloud not set up (required). Local rules, memory, reminders and the queue still work offline."
      return 0
    fi
    if ! [[ "$key" =~ ^[A-Za-z0-9_.-]+$ ]]; then
      say "That key has unexpected characters. Paste only the $label API key."
      key=""
      if [ ! -t 0 ] || [ -n "${XCORE_CLOUD_KEY:-}${XCORE_GROQ_KEY:-}" ]; then
        GROQ_KEY=""; GROQ_MODEL=""; return 0
      fi
      continue
    fi
    tmp=$(mktemp)
    if [ "$kind" = "anthropic" ]; then
      code=$(printf 'header = "x-api-key: %s"\nheader = "anthropic-version: 2023-06-01"\n' "$key" |
        curl -sS --max-time 15 -K - -o "$tmp" -w '%{http_code}' \
          "$models_url" 2>/dev/null || true)
    else
      code=$(printf 'header = "Authorization: Bearer %s"\n' "$key" |
        curl -sS --max-time 15 -K - -o "$tmp" -w '%{http_code}' \
          "$models_url" 2>/dev/null || true)
    fi
    if [ "$code" = "200" ]; then
      if [ "$kind" = "groq" ] || [ "$kind" = "openai" ] || [ "$kind" = "xai" ] || [ "$kind" = "anthropic" ] || [ "$kind" = "openrouter" ] || [ "$kind" = "cerebras" ]; then
        model=$(pick_model "$tmp")
      fi
      if [ -z "$model" ] && [ -n "$current_model" ]; then model="$current_model"; fi
      if [ -z "$model" ] && [ -n "${XCORE_CLOUD_MODEL:-}" ]; then model="$XCORE_CLOUD_MODEL"; fi
      if [ -z "$model" ]; then model="$default_model"; fi
      if [ -z "$model" ] && [ -t 0 ]; then
        read -r -p "$label model ID (for example a current chat model): " model || true
        model=${model//[[:space:]]/}
      fi
      rm -f "$tmp"
      if [ -z "$model" ]; then
        say "$label key accepted, but no model is selected. Set XCORE_CLOUD_MODEL and run setup again."
        GROQ_KEY=""; GROQ_MODEL=""; CLOUD_KIND="$kind"; CLOUD_PROFILE="$profile"; CLOUD_URL="$custom_url"
        return 0
      fi
      GROQ_KEY="$key"
      GROQ_MODEL="$model"
      CLOUD_KIND="$kind"; CLOUD_PROFILE="$profile"; CLOUD_URL="$custom_url"
      say "$label key accepted. Model: $model"
      return 0
    fi
    rm -f "$tmp"
    if [ "$code" = "401" ] || [ "$code" = "403" ]; then
      say "$label rejected that key (HTTP $code)."
      key=""
      if [ ! -t 0 ] || [ -n "${XCORE_CLOUD_KEY:-}${XCORE_GROQ_KEY:-}" ]; then
        GROQ_KEY=""; GROQ_MODEL=""; return 0
      fi
      continue
    fi
    model="${XCORE_CLOUD_MODEL:-${current_model:-$default_model}}"
    say "Could not verify the key now (HTTP ${code:-no response}). Keeping it with model ${model:-unset}."
    GROQ_KEY="$key"
    GROQ_MODEL="$model"
    CLOUD_KIND="$kind"; CLOUD_PROFILE="$profile"; CLOUD_URL="$custom_url"
    return 0
  done
}

ask_bot() {
  local token="" current="${JARVIS_BOT_TOKEN:-}"
  if [ "${XCORE_BOT_TOKEN+x}" = "x" ]; then
    token=${XCORE_BOT_TOKEN//[[:space:]]/}
    if [ "$token" = "off" ] || [ "$token" = "OFF" ] || [ "$token" = "none" ]; then
      token=""
    fi
    if [ -n "$token" ] && ! [[ "$token" =~ ^[0-9]+:[A-Za-z0-9_-]+$ ]]; then
      say "Skipping Telegram: bad bot token format."
      token=""
    fi
    BOT_TOKEN="$token"
    return 0
  fi
  if [ ! -t 0 ]; then
    BOT_TOKEN="$current"
    return 0
  fi
  while true; do
    if [ -n "$current" ]; then
      read -r -s -p "Telegram bot token (required; hidden, Enter keeps current, type 'off' to clear): " token
    else
      read -r -s -p "Telegram bot token (required; hidden, press Enter to stay offline): " token
    fi
    echo
    token=${token//[[:space:]]/}
    if [ -z "$token" ]; then
      BOT_TOKEN="$current"
      if [ -n "$current" ]; then
        say "Keeping the saved Telegram bot token."
      fi
      return 0
    fi
    if [ "$token" = "off" ] || [ "$token" = "OFF" ] || [ "$token" = "none" ]; then
      BOT_TOKEN=""
      say "Telegram is off."
      return 0
    fi
    if [[ "$token" =~ ^[0-9]+:[A-Za-z0-9_-]+$ ]]; then
      BOT_TOKEN="$token"
      say "Telegram bot token saved. Pair it after setup with: $LAUNCHER pair"
      return 0
    fi
    say "That does not look like a Telegram bot token (format 123456:ABC...). Try again."
  done
}

valid_supabase_url() {
  [[ "$1" =~ ^https://[A-Za-z0-9.-]+(:[0-9]+)?$ ]] || [[ "$1" =~ ^http://127\.0\.0\.1:[0-9]+$ ]]
}

valid_uuid() {
  [[ "$1" =~ ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$ ]]
}

dash_env_value() {
  [ -f "$DASH_ENV" ] || return 0
  sed -n "s/^$1=//p" "$DASH_ENV" | head -n 1
}

ask_backup() {
  local current_token="${SUPABASE_TOKEN:-}" current_device="${JARVIS_DEVICE:-}"
  local current_recovery="${JARVIS_RECOVERY:-}" current_mail="${JARVIS_MAIL_KEY:-}" input=""
  SUPA_TOKEN="$current_token"
  DEVICE_ID="$current_device"
  RECOVERY="$current_recovery"
  MAIL_KEY="$current_mail"
  if [ "${XCORE_SETUP_SUPABASE_TOKEN+x}" = "x" ]; then SUPA_TOKEN="${XCORE_SETUP_SUPABASE_TOKEN:-}"; fi
  if [ "${XCORE_SETUP_DEVICE_ID+x}" = "x" ]; then DEVICE_ID="${XCORE_SETUP_DEVICE_ID:-}"; fi
  if [ "${XCORE_SETUP_RECOVERY+x}" = "x" ]; then RECOVERY="${XCORE_SETUP_RECOVERY:-}"; fi
  if [ "${XCORE_SETUP_MAIL_KEY+x}" = "x" ]; then MAIL_KEY="${XCORE_SETUP_MAIL_KEY:-}"; fi
  if [ -z "$SUPABASE_URL" ] || [ -z "$SUPABASE_ANON_KEY" ]; then
    say "Supabase backup and sync need the dashboard Supabase settings (required)."
    say "Encrypted relay also needs Supabase (required)."
    add_missing "supabase backup and sync"
    add_missing "encrypted relay"
    return 0
  fi
  if [ -t 0 ]; then
    if [ -z "$SUPA_TOKEN" ]; then
      read -r -s -p "Supabase user access token for backup sync (required; hidden; Enter stays offline): " input || true
      echo
      input=${input//[[:space:]]/}
      [ -n "$input" ] && SUPA_TOKEN="$input"
    fi
    if [ -z "$DEVICE_ID" ]; then
      read -r -p "Backup device UUID (required; Enter generates one): " input || true
      input=${input//[[:space:]]/}
      if [ -n "$input" ]; then DEVICE_ID="$input"; else DEVICE_ID=$(random_uuid); say "Generated backup device UUID."; fi
    fi
    if [ -z "$RECOVERY" ]; then
      read -r -s -p "Backup recovery passphrase (required; hidden; Enter generates one): " input || true
      echo
      input=${input//[[:space:]]/}
      if [ -n "$input" ]; then
        RECOVERY="$input"
      else
        RECOVERY=$(random_b64url)
        say "Generated backup recovery key. It is saved in $ENV_FILE (mode 600). Copy it offline."
      fi
    fi
  fi
  [ -n "$DEVICE_ID" ] || DEVICE_ID=$(random_uuid)
  [ -n "$MAIL_KEY" ] || MAIL_KEY=$(random_b64url)
  if [ -n "$DEVICE_ID" ] && ! valid_uuid "$DEVICE_ID"; then
    say "Backup device ID is not a UUID; backup sync is off."
    DEVICE_ID=""
  fi
  if [ -z "$SUPA_TOKEN" ] || [ -z "$DEVICE_ID" ] || [ -z "$RECOVERY" ]; then
    say "Supabase backup and sync not fully set up (required)."
    add_missing "supabase backup and sync"
  fi
  if [ -z "$MAIL_KEY" ]; then
    say "Encrypted relay not set up (required)."
    add_missing "encrypted relay"
  fi
}

ask_embedding() {
  local current_model="${XCORE_EMBED_MODEL:-}" current_port="${XCORE_EMBED_PORT:-8081}"
  local current_url="${XCORE_EMBED_URL:-}" input="" bin=""
  EMBED_MODEL_NAME="${XCORE_EMBED_MODEL_NAME:-bge-small-en-v1.5}"
  EMBED_MODEL=""
  EMBED_PORT="$current_port"
  EMBED_URL=""
  if [ "${XCORE_SETUP_EMBED_MODEL+x}" = "x" ] || [ "${XCORE_SETUP_EMBED_URL+x}" = "x" ]; then
    EMBED_MODEL="${XCORE_SETUP_EMBED_MODEL:-}"
    EMBED_PORT="${XCORE_SETUP_EMBED_PORT:-$current_port}"
    EMBED_URL="${XCORE_SETUP_EMBED_URL:-}"
    if [ -n "$EMBED_MODEL" ] && [ -z "$EMBED_URL" ]; then
      EMBED_URL="http://127.0.0.1:$EMBED_PORT/v1/embeddings"
    fi
    if [ -n "$EMBED_MODEL" ] && [ ! -f "$EMBED_MODEL" ]; then
      say "Embedding model file not found: $EMBED_MODEL"
      EMBED_MODEL=""
      EMBED_URL=""
    fi
    if [ -n "$EMBED_MODEL" ] && ! llama_server_bin >/dev/null 2>&1; then
      say "llama-server was not found. Put llama-server on PATH or use a release package."
      EMBED_MODEL=""
      EMBED_URL=""
    fi
    return 0
  fi
  if [ -n "$current_model" ] && [ -f "$current_model" ] && llama_server_bin >/dev/null 2>&1; then
    EMBED_MODEL="$current_model"
    EMBED_PORT="$current_port"
    EMBED_URL="http://127.0.0.1:$EMBED_PORT/v1/embeddings"
    say "Embeddings: keeping saved model on port $EMBED_PORT."
    return 0
  fi
  if [ ! -t 0 ]; then
    if [ -n "$current_url" ]; then
      EMBED_MODEL="$current_model"
      EMBED_URL="$current_url"
    fi
    return 0
  fi
  if [ -n "$current_url" ]; then
    EMBED_MODEL="$current_model"
    EMBED_URL="$current_url"
    say "Embeddings: keeping saved endpoint $EMBED_URL."
    return 0
  fi
  if command -v curl >/dev/null 2>&1 && curl -fsS --max-time 1 "http://127.0.0.1:$current_port/health" >/dev/null 2>&1; then
    EMBED_MODEL=""
    EMBED_PORT="$current_port"
    EMBED_URL="http://127.0.0.1:$EMBED_PORT/v1/embeddings"
    say "Embeddings: using the running local server on port $EMBED_PORT (optional)."
    return 0
  fi
  say "Embeddings (optional): use a local llama.cpp embedding model such as bge-small-en-v1.5 Q8, or a loopback embedding URL. Keyword search works without embeddings."
  while true; do
    read -r -p "Embedding GGUF path or loopback URL (optional; Enter uses keyword search): " input || true
    input=${input//[[:space:]]/}
    if [ -z "$input" ]; then
      say "Embeddings not set up (optional). Local keyword search stays available."
      return 0
    fi
    if [ "$input" = "off" ] || [ "$input" = "OFF" ] || [ "$input" = none ]; then
      return 0
    fi
    if [[ "$input" =~ ^https?:// ]]; then
      EMBED_MODEL=""
      EMBED_URL="$input"
      say "Embeddings endpoint saved."
      return 0
    fi
    [ -f "$input" ] || { say "File not found: $input"; continue; }
    EMBED_MODEL="$input"
    while true; do
      read -r -p "Embedding server port [$current_port]: " input || true
      input=${input//[[:space:]]/}
      input=${input:-$current_port}
      if [[ "$input" =~ ^[0-9]+$ ]] && [ "$input" -ge 1024 ] && [ "$input" -le 65535 ] && [ "$input" != "${JARVIS_PORT:-8765}" ]; then
        EMBED_PORT="$input"
        break
      fi
      say "Use a free port from 1024 to 65535, different from the gateway port."
    done
    bin=$(llama_server_bin) || true
    if [ -z "$bin" ]; then
      say "llama-server was not found. Install it on PATH or use a release package. Embeddings are not on yet."
      EMBED_MODEL=""
      return 0
    fi
    EMBED_URL="http://127.0.0.1:$EMBED_PORT/v1/embeddings"
    say "Embeddings: $EMBED_MODEL_NAME will start on port $EMBED_PORT."
    return 0
  done
}

ask_voice() {
  local current_model="${WHISPER_MODEL:-}" current_input="${JARVIS_INPUT:-}" current_mic="${JARVIS_MIC:-}"
  local current_key="${JARVIS_KEY:-}" current_button="${JARVIS_BUTTON:-}" current_reply="${JARVIS_VOICE_REPLY:-}"
  local input="" missing_bins="" b=""
  VOICE_MODEL="$current_model"
  VOICE_INPUT="$current_input"
  VOICE_MIC="$current_mic"
  VOICE_KEY="$current_key"
  VOICE_BUTTON="$current_button"
  VOICE_REPLY="$current_reply"
  if [ "${XCORE_SETUP_WHISPER_MODEL+x}" = "x" ]; then VOICE_MODEL="${XCORE_SETUP_WHISPER_MODEL:-}"; fi
  if [ "${XCORE_SETUP_VOICE_REPLY+x}" = "x" ]; then VOICE_REPLY="${XCORE_SETUP_VOICE_REPLY:-}"; fi
  if [ "${XCORE_SETUP_JARVIS_INPUT+x}" = "x" ]; then VOICE_INPUT="${XCORE_SETUP_JARVIS_INPUT:-}"; fi
  if [ "${XCORE_SETUP_JARVIS_MIC+x}" = "x" ]; then VOICE_MIC="${XCORE_SETUP_JARVIS_MIC:-}"; fi
  if [ "${XCORE_SETUP_JARVIS_KEY+x}" = "x" ]; then VOICE_KEY="${XCORE_SETUP_JARVIS_KEY:-}"; fi
  if [ "${XCORE_SETUP_JARVIS_BUTTON+x}" = "x" ]; then VOICE_BUTTON="${XCORE_SETUP_JARVIS_BUTTON:-}"; fi
  if [ -n "$VOICE_MODEL" ] && [ ! -f "$VOICE_MODEL" ]; then
    say "Whisper model file not found: $VOICE_MODEL"
    VOICE_MODEL=""
  fi
  if [ -t 0 ] && [ "${XCORE_SETUP_WHISPER_MODEL+x}" != "x" ]; then
    if [ -n "$VOICE_MODEL" ]; then
      read -r -p "Whisper model path (required for voice; Enter keeps saved): " input || true
    else
      read -r -p "Whisper model path (required for voice; Enter stays offline): " input || true
    fi
    input=${input//[[:space:]]/}
    if [ -n "$input" ] && [ "$input" != "off" ] && [ "$input" != "OFF" ] && [ "$input" != none ]; then
      if [ -f "$input" ]; then VOICE_MODEL="$input"; else say "File not found: $input"; fi
    elif [ "$input" = "off" ] || [ "$input" = "OFF" ] || [ "$input" = none ]; then
      VOICE_MODEL=""
    fi
  fi
  for b in whisper-cli ffmpeg espeak-ng; do
    command -v "$b" >/dev/null 2>&1 || missing_bins="$missing_bins $b"
  done
  if [ -n "$VOICE_MODEL" ]; then
    [ -n "$VOICE_REPLY" ] || VOICE_REPLY="1"
    if [ -t 0 ] && [ "${XCORE_SETUP_JARVIS_INPUT+x}" != "x" ] && [ -z "$VOICE_INPUT" ]; then
      read -r -p "Button input device (e.g. /dev/input/eventN; Enter skips physical button): " input || true
      input=${input//[[:space:]]/}
      [ -n "$input" ] && VOICE_INPUT="$input"
    fi
    if [ -t 0 ] && [ "${XCORE_SETUP_JARVIS_MIC+x}" != "x" ] && [ -z "$VOICE_MIC" ] && [ -n "$VOICE_INPUT" ]; then
      read -r -p "Microphone command (termux or tinycap): " input || true
      input=${input//[[:space:]]/}
      case "$input" in termux | tinycap) VOICE_MIC="$input" ;; esac
    fi
  fi
  if [ -n "$VOICE_MIC" ] && [ "$VOICE_MIC" != termux ] && [ "$VOICE_MIC" != tinycap ]; then
    say "Ignoring JARVIS_MIC=$VOICE_MIC: use termux or tinycap."
    VOICE_MIC=""
  fi
  if [ -n "$missing_bins" ]; then
    say "Voice needs these tools on PATH:$missing_bins"
  fi
  if [ -z "$VOICE_MODEL" ] || [ -n "$missing_bins" ]; then
    say "Voice not fully set up (optional; local rules and text chat still work)."
  else
    say "Voice: Whisper model and tools are set."
  fi
}

ask_mcp() {
  local current="$DATA_DIR/mcp.json" input="" src=""
  MCP_CONFIG=""
  if [ "${XCORE_SETUP_MCP_CONFIG+x}" = "x" ]; then
    src="${XCORE_SETUP_MCP_CONFIG:-}"
    if [ -n "$src" ] && [ "$src" != off ] && [ "$src" != OFF ] && [ "$src" != none ]; then
      if [ -f "$src" ]; then
        cp -- "$src" "$current" && chmod 600 "$current" && MCP_CONFIG="$src"
      else
        say "MCP config file not found: $src"
      fi
    elif [ -z "$src" ]; then
      rm -f "$current"
    fi
  elif [ ! -t 0 ]; then
    [ -f "$current" ] && MCP_CONFIG="$current"
  else
    if [ -f "$current" ]; then
      say "MCP tools: keeping $current. Press Enter to keep it."
    else
      say "MCP tools (required): give a private mcp.json with owner-approved servers."
    fi
    read -r -p "Path to mcp.json (required; Enter keeps existing or stays offline): " input || true
    input=${input//[[:space:]]/}
    if [ -n "$input" ] && [ "$input" != off ] && [ "$input" != OFF ] && [ "$input" != none ]; then
      if [ "$input" = "$current" ]; then
        MCP_CONFIG="$input"
      elif [ -f "$input" ]; then
        cp -- "$input" "$current" && chmod 600 "$current" && MCP_CONFIG="$input"
        say "MCP config installed: $current"
      else
        say "File not found: $input"
      fi
    elif [ "$input" = "off" ] || [ "$input" = "OFF" ] || [ "$input" = none ]; then
      rm -f "$current"
    fi
  fi
  if [ -f "$current" ] && mcp_usable "$current"; then
    [ -n "$MCP_CONFIG" ] || MCP_CONFIG="$current"
    say "MCP config saved. Setup checks the servers after start."
  else
    if [ -f "$current" ]; then
      say "MCP config has no usable enabled servers (required). Need an https URL with probe or an absolute executable command, plus an approved tool in $current."
    else
      say "MCP tools not set up (required)."
    fi
    add_missing "mcp tools"
  fi
}

ask_google() {
  local id="${GOOGLE_CLIENT_ID:-}" secret="${GOOGLE_CLIENT_SECRET:-}" input=""
  if [ "${XCORE_SETUP_GOOGLE_CLIENT_ID+x}" = "x" ]; then id="${XCORE_SETUP_GOOGLE_CLIENT_ID:-}"; fi
  if [ "${XCORE_SETUP_GOOGLE_CLIENT_SECRET+x}" = "x" ]; then secret="${XCORE_SETUP_GOOGLE_CLIENT_SECRET:-}"; fi
  case "$id" in off | OFF | none) id="" ;; esac
  if [ -t 0 ] && [ "${XCORE_SETUP_GOOGLE_CLIENT_ID+x}" != "x" ]; then
    if [ -n "$id" ]; then
      read -r -p "Google OAuth client ID (required; Enter keeps saved, type 'off' to clear): " input || true
    else
      read -r -p "Google OAuth client ID (required; Enter stays offline): " input || true
    fi
    input=${input//[[:space:]]/}
    if [ -n "$input" ]; then
      case "$input" in
        off | OFF | none) id=""; secret="" ;;
        *) id="$input" ;;
      esac
    fi
    if [ -n "$id" ] && [ "${XCORE_SETUP_GOOGLE_CLIENT_SECRET+x}" != "x" ]; then
      read -r -s -p "Google OAuth client secret (hidden, optional; Enter keeps current): " input || true
      echo
      input=${input//[[:space:]]/}
      [ -n "$input" ] && secret="$input"
    fi
  fi
  if [ -n "$id" ] && ! [[ "$id" =~ ^[A-Za-z0-9._-]+$ ]]; then
    say "Google client ID has unexpected characters."
    id=""
  fi
  if [ -n "$secret" ] && ! [[ "$secret" =~ ^[A-Za-z0-9._-]+$ ]]; then
    say "Google client secret has unexpected characters."
    secret=""
  fi
  GOOGLE_ID="$id"
  GOOGLE_SECRET="$secret"
  if [ -z "$GOOGLE_ID" ]; then
    say "Google accounts not set up (required)."
    add_missing "google oauth"
  fi
}

ask_lan() {
  local current="${JARVIS_LAN:-}" input=""
  LAN_ADDR=""
  if [ "${XCORE_SETUP_LAN+x}" = "x" ]; then
    input="${XCORE_SETUP_LAN:-}"
    case "$input" in off | OFF | none) input="" ;; esac
    if [ -n "$input" ]; then
      if valid_private_ipv4 "$input"; then LAN_ADDR="$input"; else say "Ignoring LAN address $input: use a private IPv4 address."; fi
    fi
  elif [ ! -t 0 ]; then
    if [ -n "$current" ] && valid_private_ipv4 "$current"; then LAN_ADDR="$current"; fi
  else
    if [ -n "$current" ] && valid_private_ipv4 "$current"; then
      say "LAN HTTP: keeping $current (required; use only on an encrypted network)."
    else
      say "LAN HTTP (required; use only on an encrypted network; HTTP is cleartext)."
    fi
    read -r -p "Private LAN IPv4 address (required; Enter stays offline, type 'off' to clear): " input || true
    input=${input//[[:space:]]/}
    if [ -z "$input" ]; then
      [ -n "$current" ] && valid_private_ipv4 "$current" && LAN_ADDR="$current"
    elif [ "$input" = "off" ] || [ "$input" = "OFF" ] || [ "$input" = none ]; then
      LAN_ADDR=""
    elif valid_private_ipv4 "$input"; then
      LAN_ADDR="$input"
    else
      say "Use a private IPv4 address: 10.x.x.x, 172.16-31.x.x or 192.168.x.x."
      [ -n "$current" ] && valid_private_ipv4 "$current" && LAN_ADDR="$current"
    fi
  fi
  if [ -z "$LAN_ADDR" ]; then
    say "LAN HTTP not set up (required)."
    add_missing "lan http"
  else
    say "LAN HTTP: $LAN_ADDR (cleartext; use only on an encrypted network)."
  fi
}

check_laptop_tools() {
  local missing="" t=""
  for t in python3 git npm; do
    command -v "$t" >/dev/null 2>&1 || missing="$missing $t"
  done
  if [ -n "$missing" ]; then
    say "Laptop tools need these tools on PATH:$missing"
    add_missing "laptop tools"
  else
    say "Laptop tools: on (ingestion, training, web viewer)."
  fi
}

check_second_a10() {
  local out="" names=""
  out=$(cd "$DATA_DIR" && "$JARVIS" nodes 2>/dev/null) || out=""
  if nodes_present "$out"; then
    if command -v python3 >/dev/null 2>&1; then
      names=$(printf '%s' "$out" | python3 -c 'import json, sys; d = json.load(sys.stdin); print(", ".join(str(x) for x in d.get("items", []) if isinstance(x, str) and x.strip()))' 2>/dev/null || true)
    fi
    if [ -n "$names" ]; then
      say "Second A10 compute node: paired ($names). This build does not route chat work to it yet."
    else
      say "Second A10 compute node: paired. This build does not route chat work to it yet."
    fi
  else
    say "Second A10 compute node not set up (required). This build has pairing only and is not wired into chat yet."
    add_missing "second A10 compute node"
  fi
}

verify_mcp_after_start() {
  local file="$DATA_DIR/mcp.json" names_out="" name out="" failed="" ok=0
  local names=()
  if [ ! -f "$file" ]; then
    say "MCP tools not set up (required)."
    add_missing "mcp tools"
    return 0
  fi
  if ! names_out=$(mcp_usable_servers "$file"); then
    say "MCP config has no usable enabled servers (required). Check $file."
    add_missing "mcp tools"
    return 0
  fi
  while IFS= read -r name; do
    [ -n "$name" ] || continue
    names+=("$name")
  done <<< "$names_out"
  for name in "${names[@]}"; do
    if out=$(cd "$DATA_DIR" && "$JARVIS" mcp list "$name" 2>/dev/null) && [ -n "$out" ] &&
      printf '%s' "$out" | grep -q '"tools"' && ! printf '%s' "$out" | grep -q '"error"'; then
      ok=$((ok + 1))
    else
      failed="$failed $name"
    fi
  done
  if [ "$ok" -gt 0 ] && [ -z "$failed" ]; then
    say "MCP tools: on ($ok server(s) answered)."
  else
    if [ -n "$failed" ]; then
      say "MCP server(s) did not answer:$failed (required). Check $file and server credentials."
    else
      say "MCP tools did not answer (required). Check $file and server credentials."
    fi
    add_missing "mcp tools"
  fi
}

verify_telegram() {
  [ -n "${BOT_TOKEN:-}" ] || return 0
  if telegram_ok "$BOT_TOKEN"; then
    say "Telegram: bot token verified with the Telegram API."
  else
    say "Telegram: bot token could not be verified with the Telegram API (required). Check the token and network."
    add_missing "telegram"
  fi
}

verify_backup() {
  [ -n "${SUPABASE_URL:-}" ] && [ -n "${SUPABASE_ANON_KEY:-}" ] || return 0
  [ -n "${SUPA_TOKEN:-}" ] && [ -n "${DEVICE_ID:-}" ] && [ -n "${RECOVERY:-}" ] || return 0
  local backup_ok=0
  if backup_owner_ok "$SUPABASE_URL" "$SUPABASE_ANON_KEY" "$SUPA_TOKEN"; then
    backup_ok=1
    say "Supabase backup and sync: access token and backup schema verified with Supabase."
  else
    say "Supabase backup and sync: Supabase did not accept the access token or backup schema (required). Check the token and run the backup SQL file."
    add_missing "supabase backup and sync"
  fi
  if [ -n "${MAIL_KEY:-}" ] && [ "$backup_ok" = "1" ]; then
    say "Encrypted relay: mail key saved and Supabase verified."
  else
    say "Encrypted relay not verified (required). Check the mail key and Supabase backup setup."
    add_missing "encrypted relay"
  fi
}

verify_voice() {
  [ -n "${VOICE_MODEL:-}" ] || return 0
  local fail="" out=""
  if [ ! -r "$VOICE_MODEL" ] || [ ! -s "$VOICE_MODEL" ]; then
    fail="Whisper model file is missing or empty"
  elif ! voice_tools_ok; then
    fail="voice tools did not run (whisper-cli, ffmpeg, espeak-ng)"
  elif [ -n "${VOICE_INPUT:-}" ] && [ ! -e "$VOICE_INPUT" ]; then
    fail="button input device not found: $VOICE_INPUT"
  else
    out=$(cd "$DATA_DIR" && "$JARVIS" voice status 2>/dev/null) || out=""
    if ! printf '%s' "$out" | grep -q '"configured":true'; then
      fail="gateway voice status is not configured"
    fi
  fi
  if [ -n "$fail" ]; then
    say "Voice not verified: $fail (optional)."
  else
    say "Voice: Whisper model, tools and gateway voice status verified."
  fi
}

verify_lan() {
  [ -n "${LAN_ADDR:-}" ] || return 0
  if ! lan_on_interface "$LAN_ADDR"; then
    say "LAN HTTP: $LAN_ADDR is not on a local network interface (required)."
    add_missing "lan http"
    return 0
  fi
  local port="${JARVIS_PORT:-8765}" code=""
  if command -v curl >/dev/null 2>&1; then
    code=$(curl -sS --max-time 3 -o /dev/null -w '%{http_code}' "http://$LAN_ADDR:$port/v1/status" 2>/dev/null || true)
  fi
  if [ -n "$code" ] && [ "$code" != "000" ]; then
    say "LAN HTTP: gateway answers on http://$LAN_ADDR:$port (cleartext; use only on an encrypted network)."
  else
    say "LAN HTTP: gateway is not listening on $LAN_ADDR:$port (required)."
    add_missing "lan http"
  fi
}

verify_dashboard() {
  [ -n "${SUPABASE_URL:-}" ] && [ -n "${SUPABASE_ANON_KEY:-}" ] && [ -n "${OWNER_ID:-}" ] || return 0
  local fail="" token="" port="${JARVIS_PORT:-8765}" code=""
  if [ ! -s "$DASH_ENV" ]; then
    fail="dashboard settings file is missing"
  elif [ ! -s "$DATA_DIR/dashboard-token.json" ]; then
    fail="dashboard token file is missing"
  elif ! supabase_ok "$SUPABASE_URL" "$SUPABASE_ANON_KEY"; then
    fail="Supabase did not accept the project URL and anon key"
  else
    if command -v python3 >/dev/null 2>&1; then
      token=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1])).get("token", ""))' "$DATA_DIR/dashboard-token.json" 2>/dev/null || true)
    fi
    [ -n "$token" ] || token=$(sed -n 's/.*"token": *"\([^"]*\)".*/\1/p' "$DATA_DIR/dashboard-token.json" 2>/dev/null | head -n 1)
    if [ -z "$token" ] || ! [[ "$token" =~ ^[A-Za-z0-9._~+/=-]+$ ]]; then
      fail="dashboard token is missing or invalid"
    elif command -v curl >/dev/null 2>&1; then
      code=$(printf 'header = "Authorization: Bearer %s"\n' "$token" |
        curl -sS --max-time 5 -K - -o /dev/null -w '%{http_code}' "http://127.0.0.1:$port/v1/status" 2>/dev/null || true)
      [ "$code" = "200" ] || fail="gateway rejected the dashboard token"
    else
      fail="curl is missing, so the dashboard token could not be checked"
    fi
  fi
  if [ -n "$fail" ]; then
    say "Dashboard not verified: $fail (required)."
    add_missing "dashboard"
  else
    say "Dashboard: Supabase project and gateway token verified."
  fi
}

start_embedder() {
  load_env
  [ -n "${XCORE_EMBED_MODEL:-}" ] || return 0
  [ -f "$XCORE_EMBED_MODEL" ] || { say "Embedding model missing: $XCORE_EMBED_MODEL"; return 1; }
  local port="${XCORE_EMBED_PORT:-8081}" pidfile="$DATA_DIR/embedder.pid" bin="" i=""
  if command -v curl >/dev/null 2>&1 && curl -fsS --max-time 1 "http://127.0.0.1:$port/health" >/dev/null 2>&1; then
    return 0
  fi
  bin=$(llama_server_bin) || { say "llama-server not found; embedding server is not running."; return 1; }
  touch "$DATA_DIR/embedder.log"
  chmod 600 "$DATA_DIR/embedder.log"
  (
    cd "$DATA_DIR" || exit 1
    nohup "$bin" --host 127.0.0.1 --port "$port" --embedding -m "$XCORE_EMBED_MODEL" >>"$DATA_DIR/embedder.log" 2>&1 </dev/null &
    echo $! >"$pidfile"
  )
  for i in $(seq 1 100); do
    if command -v curl >/dev/null 2>&1; then
      curl -fsS --max-time 1 "http://127.0.0.1:$port/health" >/dev/null 2>&1 && return 0
    elif kill -0 "$(cat "$pidfile" 2>/dev/null || true)" 2>/dev/null; then
      return 0
    fi
    sleep 0.1
  done
  say "Embedding server did not become ready. See $DATA_DIR/embedder.log"
  return 1
}

embedder_healthy() {
  [ -n "${EMBED_MODEL:-}${XCORE_EMBED_MODEL:-}" ] || return 0
  local port="${EMBED_PORT:-${XCORE_EMBED_PORT:-8081}}"
  command -v curl >/dev/null 2>&1 || return 1
  curl -fsS --max-time 2 "http://127.0.0.1:$port/health" >/dev/null 2>&1
}

stop_embedder() {
  if [ -f "$DATA_DIR/embedder.pid" ]; then
    local pid i
    pid=$(cat "$DATA_DIR/embedder.pid" 2>/dev/null || true)
    if [[ "$pid" =~ ^[1-9][0-9]+$ ]]; then
      kill "$pid" 2>/dev/null || true
      for i in $(seq 1 50); do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
      done
    fi
    rm -f "$DATA_DIR/embedder.pid"
  fi
}

cloud_label() {
  case "${CLOUD_KIND:-${JARVIS_CLOUD_PROFILE:-groq}}" in
    google|"gemini") printf 'Gemini' ;;
    openrouter) printf 'OpenRouter' ;;
    cerebras) printf 'Cerebras' ;;
    openai) printf 'OpenAI' ;;
    anthropic) printf 'Anthropic' ;;
    xai) printf 'xAI' ;;
    custom) printf 'custom provider' ;;
    *) printf 'Groq' ;;
  esac
}

configure_after_start() {
  local out=""
  if [ -n "${GROQ_KEY:-}" ]; then
    if (cd "$DATA_DIR" && "$JARVIS" cloud on >/dev/null 2>&1); then
      say "Cloud: on with $(cloud_label) (policy always). Settings: $ENV_FILE (mode 600)."
      say "Open questions go to $(cloud_label). Vault values never leave this machine."
    else
      say "Cloud: key saved, but the cloud switch did not turn on (required)."
      add_missing "cloud"
    fi
  fi
  if out=$(cd "$DATA_DIR" && "$JARVIS" brief resume 2>&1); then
    say "Morning brief: on."
  else
    say "Morning brief could not be enabled (required)."
    add_missing "morning brief"
  fi
  local embed_ok=0
  if [ -n "${EMBED_MODEL:-}" ] && ! embedder_healthy; then
    start_embedder >/dev/null 2>&1 || true
  fi
  if [ -n "${EMBED_URL:-}" ] && embedder_healthy; then
    if out=$(cd "$DATA_DIR" && "$JARVIS" embedding set local "$EMBED_MODEL_NAME" "$EMBED_URL" 2>&1); then
      embed_ok=1
    fi
  fi
  if [ "$embed_ok" = "1" ]; then
    if ! (cd "$DATA_DIR" && "$JARVIS" indexing list 2>/dev/null) | grep -q '"active":true'; then
      stop_gateway >/dev/null 2>&1 || true
      start_gateway >/dev/null 2>&1 || true
    fi
    if [ -n "${EMBED_MODEL:-}" ] && ! embedder_healthy; then
      start_embedder >/dev/null 2>&1 || true
    fi
    if [ -n "${EMBED_MODEL:-}" ] && ! embedder_healthy; then
      say "Embedding server is not running (optional). See $DATA_DIR/embedder.log"
    else
      (cd "$DATA_DIR" && "$JARVIS" indexing step >/dev/null 2>&1) || true
      if (cd "$DATA_DIR" && "$JARVIS" embedding 2>/dev/null) | grep -q '"enabled":true'; then
        say "Embeddings: on with $EMBED_MODEL_NAME at $EMBED_URL."
      else
        say "Embeddings could not be enabled (optional). Keyword search works."
      fi
    fi
  else
    if (cd "$DATA_DIR" && "$JARVIS" embedding 2>/dev/null) | grep -q '"enabled":true' && embedder_healthy; then
      say "Embeddings: on (saved configuration)."
    elif [ -n "${EMBED_URL:-}" ]; then
      say "Embedding server is not running (optional). See $DATA_DIR/embedder.log"
    else
      say "Embeddings not set up (optional). Keyword search works."
    fi
  fi
  if [ -n "${GOOGLE_ID:-}" ]; then
    out=$(cd "$DATA_DIR" && "$JARVIS" google accounts 2>/dev/null) || out=""
    if google_connected "$out"; then
      say "Google accounts: connected."
    else
      say "Google OAuth client saved, but no active Google account with refresh access is connected (required)."
      add_missing "google oauth"
    fi
  fi
  verify_mcp_after_start
  check_second_a10
  verify_telegram
  verify_backup
  verify_voice
  verify_lan
}

finish_setup_summary() {
  say ""
  say "Required service status:"
  if [ "${#REQUIRED_MISSING[@]}" -gt 0 ]; then
    say "  Not set up yet: ${REQUIRED_MISSING[*]}"
    say "  X will run offline for now. Rules, memory, reminders and the queue work offline."
    say "  Add the missing services later with: $LAUNCHER setup"
    if [ -t 0 ]; then
      local answer=""
      read -r -p "Press Enter to continue in offline mode, or Ctrl+C to stop and set up required services: " answer || true
    fi
  else
    say "  All required services are set up."
  fi
  say "Optional: local chat model (R1, add-on), embeddings, voice and Linux coding worker."
}

ask_supabase() {
  local url="" key="" owner="" input="" code=""
  url=$(dash_env_value SUPABASE_URL)
  key=$(dash_env_value SUPABASE_ANON_KEY)
  owner=$(dash_env_value OWNER_ID)
  if [ "${XCORE_SUPABASE_URL+x}" = "x" ]; then
    url="${XCORE_SUPABASE_URL%/}"
    key="${XCORE_SUPABASE_ANON_KEY:-}"
    owner="${XCORE_OWNER_ID:-}"
    if [ "$url" = "off" ] || [ "$url" = "OFF" ] || [ "$url" = "none" ]; then
      DASH_CLEAR=1
      SUPABASE_URL=""
      SUPABASE_ANON_KEY=""
      OWNER_ID=""
      return 0
    fi
    owner=${owner,,}
    if [ -z "$url" ]; then
      SUPABASE_URL=""
      SUPABASE_ANON_KEY=""
      OWNER_ID=""
      return 0
    fi
    if valid_supabase_url "$url" && [[ "$key" =~ ^[A-Za-z0-9_.-]+$ ]] && valid_uuid "$owner"; then
      SUPABASE_URL="$url"
      SUPABASE_ANON_KEY="$key"
      OWNER_ID="$owner"
    else
      say "Skipping dashboard: Supabase URL, anon key and owner UUID are all needed."
      SUPABASE_URL=""
      SUPABASE_ANON_KEY=""
      OWNER_ID=""
    fi
    return 0
  fi
  if [ ! -t 0 ]; then
    SUPABASE_URL="$url"
    SUPABASE_ANON_KEY="$key"
    OWNER_ID="$owner"
    return 0
  fi
  if [ -n "$url" ]; then
    say "Dashboard: Supabase is already set. Press Enter to keep it."
  else
    say "Dashboard (required): needs a Supabase project with one owner Auth user."
  fi
  while true; do
    read -r -p "Supabase project URL (required; Enter stays offline, type 'off' to clear): " input
    input=${input//[[:space:]]/}
    if [ -z "$input" ]; then
      if [ -n "$url" ]; then
        SUPABASE_URL="$url"
        SUPABASE_ANON_KEY="$key"
        OWNER_ID="$owner"
      else
        SUPABASE_URL=""
        SUPABASE_ANON_KEY=""
        OWNER_ID=""
        say "Dashboard not set up (required). Add it later with: xcore setup"
      fi
      return 0
    fi
    if [ "$input" = "off" ] || [ "$input" = "OFF" ] || [ "$input" = "none" ]; then
      DASH_CLEAR=1
      SUPABASE_URL=""
      SUPABASE_ANON_KEY=""
      OWNER_ID=""
      say "Dashboard is off."
      return 0
    fi
    url=${input%/}
    if valid_supabase_url "$url"; then
      break
    fi
    say "Use the project URL, for example https://abcdefgh.supabase.co"
  done
  while true; do
    if [ -n "$key" ]; then
      read -r -s -p "Supabase anon (public) key (hidden, Enter keeps current): " input
    else
      read -r -s -p "Supabase anon (public) key (hidden): " input
    fi
    echo
    input=${input//[[:space:]]/}
    [ -n "$input" ] && key="$input"
    if [[ "$key" =~ ^[A-Za-z0-9_.-]+$ ]]; then
      break
    fi
    say "That is not a valid Supabase anon key. Try again."
    key=""
  done
  while true; do
    if [ -n "$owner" ]; then
      read -r -p "Owner Auth user UUID (Enter keeps current): " input
    else
      read -r -p "Owner Auth user UUID: " input
    fi
    input=${input//[[:space:]]/}
    [ -n "$input" ] && owner="$input"
    owner=${owner,,}
    if valid_uuid "$owner"; then
      break
    fi
    say "Owner ID must be the UUID from Supabase Authentication > Users."
    owner=""
  done
  if command -v curl >/dev/null 2>&1; then
    code=$(curl -sS --max-time 10 -o /dev/null -w '%{http_code}' \
      -H "apikey: $key" "$url/auth/v1/settings" 2>/dev/null || true)
    if [ "$code" = "401" ] || [ "$code" = "403" ]; then
      say "Supabase rejected that URL or anon key (HTTP $code). Dashboard is off for now. Run xcore setup again."
      SUPABASE_URL=""
      SUPABASE_ANON_KEY=""
      OWNER_ID=""
      return 0
    fi
    if [ "$code" = "200" ]; then
      say "Supabase project accepted."
    else
      say "Could not verify Supabase now (HTTP ${code:-no response}). Keeping the values."
    fi
  fi
  SUPABASE_URL="$url"
  SUPABASE_ANON_KEY="$key"
  OWNER_ID="$owner"
}

write_env() {
  local tmp="$DATA_DIR/.env.sh.tmp" extras="" profile="${CLOUD_PROFILE:-groq}"
  if [ -f "$ENV_FILE" ]; then
    extras=$(grep -vE '^export (JARVIS_CLOUD_(PROFILE|URL|KEY|MODEL|POLICY|PROBE_A|PROBE_B|TIMEOUT_MS|TOKENS|MICROS|CALL_MICROS)|JARVIS_BOT_TOKEN|JARVIS_PORT|JARVIS_DASHBOARD_PORT|JARVIS_LAN|XCORE_EMBED_MODEL|XCORE_EMBED_PORT|XCORE_EMBED_URL|XCORE_EMBED_MODEL_NAME|WHISPER_MODEL|JARVIS_VOICE_REPLY|JARVIS_INPUT|JARVIS_MIC|JARVIS_KEY|JARVIS_BUTTON|JARVIS_PIPER|GOOGLE_CLIENT_ID|GOOGLE_CLIENT_SECRET|SUPABASE_URL|SUPABASE_ANON_KEY|SUPABASE_TOKEN|JARVIS_DEVICE|JARVIS_RECOVERY|JARVIS_MAIL_KEY)=' "$ENV_FILE" 2>/dev/null |
      grep -v -e '^# Project-X local settings' -e '^# Edit limits below' || true)
  fi
  {
    say "# Project-X local settings. Private: do not commit or share."
    say "# Edit limits below, then run: xcore restart"
    if [ -n "$GROQ_KEY" ]; then
      printf 'export JARVIS_CLOUD_PROFILE=%s\n' "$profile"
      if [ -n "${CLOUD_URL:-}" ]; then
        printf 'export JARVIS_CLOUD_URL=%q\n' "$CLOUD_URL"
      fi
      printf 'export JARVIS_CLOUD_KEY=%q\n' "$GROQ_KEY"
      printf 'export JARVIS_CLOUD_MODEL=%q\n' "$GROQ_MODEL"
      printf 'export JARVIS_CLOUD_POLICY=always\n'
      printf 'export JARVIS_CLOUD_PROBE_A=%q\n' "$PROBE_A"
      printf 'export JARVIS_CLOUD_PROBE_B=%q\n' "$PROBE_B"
      printf 'export JARVIS_CLOUD_TIMEOUT_MS=15000\n'
      printf 'export JARVIS_CLOUD_TOKENS=20000\n'
      printf 'export JARVIS_CLOUD_MICROS=1000000\n'
      printf 'export JARVIS_CLOUD_CALL_MICROS=100000\n'
    else
      printf 'export JARVIS_CLOUD_POLICY=never\n'
    fi
    if [ -n "$BOT_TOKEN" ]; then
      printf 'export JARVIS_BOT_TOKEN=%q\n' "$BOT_TOKEN"
    fi
    if [ -n "$LAN_ADDR" ]; then
      printf 'export JARVIS_LAN=%q\n' "$LAN_ADDR"
    fi
    if [ -n "$EMBED_PORT" ]; then
      printf 'export XCORE_EMBED_PORT=%s\n' "$EMBED_PORT"
    fi
    if [ -n "$EMBED_URL" ]; then
      printf 'export XCORE_EMBED_URL=%q\n' "$EMBED_URL"
    fi
    if [ -n "$EMBED_MODEL" ]; then
      printf 'export XCORE_EMBED_MODEL=%q\n' "$EMBED_MODEL"
    fi
    if [ -n "$EMBED_MODEL_NAME" ]; then
      printf 'export XCORE_EMBED_MODEL_NAME=%q\n' "$EMBED_MODEL_NAME"
    fi
    if [ -n "$VOICE_MODEL" ]; then
      printf 'export WHISPER_MODEL=%q\n' "$VOICE_MODEL"
    fi
    if [ -n "$VOICE_REPLY" ]; then
      printf 'export JARVIS_VOICE_REPLY=%q\n' "$VOICE_REPLY"
    fi
    if [ -n "$VOICE_INPUT" ]; then
      printf 'export JARVIS_INPUT=%q\n' "$VOICE_INPUT"
    fi
    if [ -n "$VOICE_MIC" ]; then
      printf 'export JARVIS_MIC=%q\n' "$VOICE_MIC"
    fi
    if [ -n "$VOICE_KEY" ]; then
      printf 'export JARVIS_KEY=%q\n' "$VOICE_KEY"
    fi
    if [ -n "$VOICE_BUTTON" ]; then
      printf 'export JARVIS_BUTTON=%q\n' "$VOICE_BUTTON"
    fi
    if [ -n "$GOOGLE_ID" ]; then
      printf 'export GOOGLE_CLIENT_ID=%q\n' "$GOOGLE_ID"
    fi
    if [ -n "$GOOGLE_SECRET" ]; then
      printf 'export GOOGLE_CLIENT_SECRET=%q\n' "$GOOGLE_SECRET"
    fi
    if [ -n "$SUPABASE_URL" ]; then
      printf 'export SUPABASE_URL=%q\n' "$SUPABASE_URL"
      printf 'export SUPABASE_ANON_KEY=%q\n' "$SUPABASE_ANON_KEY"
    fi
    if [ -n "$SUPA_TOKEN" ]; then
      printf 'export SUPABASE_TOKEN=%q\n' "$SUPA_TOKEN"
    fi
    if [ -n "$DEVICE_ID" ]; then
      printf 'export JARVIS_DEVICE=%q\n' "$DEVICE_ID"
    fi
    if [ -n "$RECOVERY" ]; then
      printf 'export JARVIS_RECOVERY=%q\n' "$RECOVERY"
    fi
    if [ -n "$MAIL_KEY" ]; then
      printf 'export JARVIS_MAIL_KEY=%q\n' "$MAIL_KEY"
    fi
    if [ -n "${JARVIS_PORT:-}" ]; then
      printf 'export JARVIS_PORT=%s\n' "$JARVIS_PORT"
    fi
    if [ -n "${JARVIS_DASHBOARD_PORT:-}" ]; then
      printf 'export JARVIS_DASHBOARD_PORT=%s\n' "$JARVIS_DASHBOARD_PORT"
    fi
    if [ -n "$extras" ]; then
      printf '%s\n' "$extras"
    fi
  } >"$tmp"
  chmod 600 "$tmp"
  mv -f "$tmp" "$ENV_FILE"
}

load_env() {
  if [ -f "$ENV_FILE" ]; then
    # Clear values that setup manages so a removed setting does not stay in
    # the shell and pass to the gateway from an older file version. Keep
    # JARVIS_PORT and JARVIS_BOT_TOKEN when the calling shell set them.
    _load_port="${JARVIS_PORT-}"
    _load_bot="${JARVIS_BOT_TOKEN-}"
    _load_port_set=0
    _load_bot_set=0
    [ "${JARVIS_PORT+x}" = "x" ] && _load_port_set=1
    [ "${JARVIS_BOT_TOKEN+x}" = "x" ] && _load_bot_set=1
    unset JARVIS_CLOUD_PROFILE JARVIS_CLOUD_KEY JARVIS_CLOUD_MODEL JARVIS_CLOUD_POLICY \
      JARVIS_CLOUD_PROBE_A JARVIS_CLOUD_PROBE_B JARVIS_CLOUD_TIMEOUT_MS \
      JARVIS_CLOUD_TOKENS JARVIS_CLOUD_MICROS JARVIS_CLOUD_CALL_MICROS \
      JARVIS_DASHBOARD_PORT JARVIS_LAN XCORE_EMBED_MODEL XCORE_EMBED_PORT \
      XCORE_EMBED_URL XCORE_EMBED_MODEL_NAME WHISPER_MODEL JARVIS_VOICE_REPLY \
      JARVIS_INPUT JARVIS_MIC JARVIS_KEY JARVIS_BUTTON JARVIS_PIPER \
      GOOGLE_CLIENT_ID GOOGLE_CLIENT_SECRET SUPABASE_URL SUPABASE_ANON_KEY \
      SUPABASE_TOKEN JARVIS_DEVICE JARVIS_RECOVERY JARVIS_MAIL_KEY JARVIS_CLOUD_URL
    set -a
    # shellcheck disable=SC1090
    . "$ENV_FILE"
    set +a
    if [ "$_load_port_set" = "1" ]; then
      export JARVIS_PORT="$_load_port"
    fi
    if [ "$_load_bot_set" = "1" ]; then
      export JARVIS_BOT_TOKEN="$_load_bot"
    fi
    case "${JARVIS_CLOUD_PROFILE:-groq}" in
      google|"gemini") CLOUD_KIND="gemini"; CLOUD_PROFILE="google" ;;
      groq) CLOUD_KIND="groq"; CLOUD_PROFILE="groq" ;;
      openrouter|cerebras|openai|anthropic|xai|custom) CLOUD_KIND="${JARVIS_CLOUD_PROFILE}"; CLOUD_PROFILE="${JARVIS_CLOUD_PROFILE}" ;;
      *) CLOUD_KIND="groq"; CLOUD_PROFILE="groq" ;;
    esac
    CLOUD_URL="${JARVIS_CLOUD_URL:-}"
  fi
}

is_running() {
  [ -d "$DATA_DIR" ] && [ -x "$JARVIS" ] || return 1
  (cd "$DATA_DIR" && "$JARVIS" status >/dev/null 2>&1)
}

choose_port() {
  local requested=$1 fallback=${2:-8765} port=""
  if command -v python3 >/dev/null 2>&1; then
    port=$(python3 - "$requested" "$fallback" <<'PY' || true
import socket, sys
try:
    start = int(sys.argv[1])
except ValueError:
    start = int(sys.argv[2])
if not 1 <= start <= 65535:
    start = int(sys.argv[2])
for number in range(start, min(start + 64, 65536)):
    sock = socket.socket()
    try:
        sock.bind(("127.0.0.1", number))
    except OSError:
        continue
    finally:
        sock.close()
    print(number)
    break
else:
    sys.exit(1)
PY
)
  fi
  if [[ "$port" =~ ^[0-9]+$ ]] && [ "$port" -ge 1 ] && [ "$port" -le 65535 ]; then
    printf '%s' "$port"
  else
    printf '%s' "$requested"
  fi
}

save_env_value() {
  local key=$1 value=$2 tmp="$DATA_DIR/.env.sh.tmp"
  [ -f "$ENV_FILE" ] || return 0
  grep -v "^export ${key}=" "$ENV_FILE" >"$tmp" || true
  printf 'export %s=%s\n' "$key" "$value" >>"$tmp"
  chmod 600 "$tmp"
  mv -f "$tmp" "$ENV_FILE"
}

update_dashboard_gateway_url() {
  local port=$1 tmp="$DASH_ENV.tmp"
  [ -f "$DASH_ENV" ] || return 0
  grep -v '^JARVIS_GATEWAY_URL=' "$DASH_ENV" >"$tmp" || true
  printf 'JARVIS_GATEWAY_URL=http://127.0.0.1:%s\n' "$port" >>"$tmp"
  chmod 600 "$tmp"
  mv -f "$tmp" "$DASH_ENV"
}

start_gateway() {
  mkdir -p "$DATA_DIR"
  chmod 700 "$DATA_DIR"
  if declare -F start_r1 >/dev/null; then start_r1 || return 1; fi
  if is_running; then
    return 0
  fi
  [ -x "$JARVIS" ] || build_jarvis
  load_env
  start_embedder || true
  local requested="${JARVIS_PORT:-8765}" port
  port=$(choose_port "$requested" 8765)
  if [ "$port" != "$requested" ]; then
    printf 'xcore: port %s is busy; using HTTP port %s (saved in %s).\n' "$requested" "$port" "$ENV_FILE" >&2
    export JARVIS_PORT="$port"
    save_env_value JARVIS_PORT "$port"
    update_dashboard_gateway_url "$port"
    if dashboard_running; then
      stop_dashboard >/dev/null 2>&1 || true
      say "Dashboard stopped to use the new gateway port. Start it again with: xcore dashboard"
    fi
  fi
  touch "$LOG_FILE"
  chmod 600 "$LOG_FILE"
  (
    cd "$DATA_DIR" || exit 1
    nohup "$JARVIS" serve >>"$LOG_FILE" 2>&1 </dev/null &
    echo $! >"$PID_FILE"
  )
  local i
  for i in $(seq 1 50); do
    if is_running; then
      if [ -n "${JARVIS_CLOUD_KEY:-}" ] && [ "${JARVIS_CLOUD_POLICY:-}" = "always" ]; then
        (cd "$DATA_DIR" && "$JARVIS" cloud on >/dev/null 2>&1) || true
      fi
      return 0
    fi
    sleep 0.1
  done
  say "X did not start. Last log lines:"
  tail -n 20 "$LOG_FILE" >&2 || true
  return 1
}

stop_gateway() {
  if declare -F stop_r1 >/dev/null; then stop_r1; fi
  if [ -f "$PID_FILE" ]; then
    local pid
    pid=$(cat "$PID_FILE" 2>/dev/null || true)
    # The gateway disables process dumps, so /proc/PID/exe may be unreadable.
    local executable
    if [[ "$pid" =~ ^[1-9][0-9]+$ ]] &&
      IFS= read -r -d '' executable 2>/dev/null <"/proc/$pid/cmdline" &&
      [[ $executable == "$JARVIS" ]] && kill "$pid" 2>/dev/null; then
      local i
      for i in $(seq 1 50); do
        is_running || break
        sleep 0.1
      done
      say "X stopped."
    else
      say "X was not running."
    fi
    rm -f "$PID_FILE"
  elif is_running; then
    say "X is running, but there is no pid file in $DATA_DIR."
    say "Start it with this script next time so it can stop it."
    return 1
  else
    say "X was not running."
  fi
  stop_embedder
}

add_path_to_rc() {
  local block='# >>> Project-X xcore >>>
case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) export PATH="$HOME/.local/bin:$PATH" ;; esac
# <<< Project-X xcore <<<'
  local rc
  for rc in "$HOME/.bashrc" "$HOME/.zshrc"; do
    [ "$rc" = "$HOME/.zshrc" ] && [ ! -f "$rc" ] && continue
    touch "$rc"
    if ! grep -qF '# >>> Project-X xcore >>>' "$rc"; then
      printf '\n%s\n' "$block" >>"$rc"
    fi
  done
}

install_launcher() {
  mkdir -p "$BIN_DIR"
  chmod 700 "$BIN_DIR" 2>/dev/null || true
  {
    printf '#!%s\n' "$BASH"
    if [[ $LAUNCHER == */xcore-r1 ]]; then
      printf 'export XCORE_HOME=%q\n' "$DATA_DIR"
    else
      printf 'if [ -z "${XCORE_HOME:-}" ]; then export XCORE_HOME=%q; fi\n' "$DATA_DIR"
    fi
    printf 'exec %q' "$BASH"
    printf ' %q' "$SELF"
    printf ' "${@:-open}"\n'
  } >"$LAUNCHER.tmp"
  chmod 755 "$LAUNCHER.tmp"
  mv -f "$LAUNCHER.tmp" "$LAUNCHER"
  add_path_to_rc
  case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *)
      say "Run this once or open a new terminal: export PATH=\"$BIN_DIR:\$PATH\""
      ;;
  esac
}

ask_gateway_public_url() {
  local current="" input=""
  current=$(dash_env_value JARVIS_GATEWAY_URL)
  case "$current" in
    http://127.0.0.1:* | http://localhost:* | "") current="" ;;
  esac
  if [ "${XCORE_GATEWAY_URL+x}" = "x" ]; then
    input="${XCORE_GATEWAY_URL%/}"
    case "$input" in
      off | OFF | none) input="" ;;
    esac
    if [ -z "$input" ] || [[ "$input" =~ ^https://[A-Za-z0-9.:-]+(/[A-Za-z0-9._~/-]*)?$ ]]; then
      GATEWAY_PUBLIC_URL="$input"
    else
      say "Skipping public gateway URL: use an https:// URL."
      GATEWAY_PUBLIC_URL=""
    fi
    return 0
  fi
  if [ ! -t 0 ]; then
    GATEWAY_PUBLIC_URL="$current"
    return 0
  fi
  while true; do
    if [ -n "$current" ]; then
      read -r -p "Public HTTPS gateway URL for the Vercel dashboard (Enter keeps current, 'off' clears): " input
    else
      read -r -p "Public HTTPS gateway URL for the Vercel dashboard (required for direct mode; Enter uses relay mode): " input
    fi
    input=${input%/}
    if [ -z "$input" ]; then
      GATEWAY_PUBLIC_URL="$current"
      return 0
    fi
    if [ "$input" = "off" ] || [ "$input" = "OFF" ] || [ "$input" = "none" ]; then
      GATEWAY_PUBLIC_URL=""
      say "Vercel direct mode URL cleared."
      return 0
    fi
    if [[ "$input" =~ ^https://[A-Za-z0-9.:-]+(/[A-Za-z0-9._~/-]*)?$ ]]; then
      GATEWAY_PUBLIC_URL="$input"
      return 0
    fi
    say "Use the https:// tunnel URL to the gateway, for example https://gateway.example.ts.net"
  done
}

write_dashboard() {
  local port="${JARVIS_PORT:-8765}" json="" token="" tmp="" dtmp=""
  local gateway_url="${GATEWAY_PUBLIC_URL:-http://127.0.0.1:$port}"
  json=$(cd "$DATA_DIR" && "$JARVIS" token new --scope admin,tasks,status,chat,time,memory:read,memory:write,worker 2>/dev/null) || json=""
  if command -v python3 >/dev/null 2>&1; then
    token=$(printf '%s' "$json" | python3 -c 'import json, sys
print(json.load(sys.stdin)["token"])' 2>/dev/null || true)
  fi
  [ -n "$token" ] || token=$(printf '%s' "$json" | sed -n 's/.*"token": *"\([^"]*\)".*/\1/p')
  [ -n "$token" ] || die "Could not create the dashboard token."
  mkdir -p "$DATA_DIR" "$DASH_DIR"
  tmp="$DATA_DIR/.dashboard-token.json.tmp"
  printf '%s\n' "$json" >"$tmp"
  chmod 600 "$tmp"
  mv -f "$tmp" "$DATA_DIR/dashboard-token.json"
  dtmp="$DASH_DIR/.env.local.tmp"
  {
    printf 'SUPABASE_URL=%s\n' "$SUPABASE_URL"
    printf 'SUPABASE_ANON_KEY=%s\n' "$SUPABASE_ANON_KEY"
    printf 'OWNER_ID=%s\n' "$OWNER_ID"
    printf 'JARVIS_GATEWAY_URL=%s\n' "$gateway_url"
    printf 'JARVIS_GATEWAY_TOKEN=%s\n' "$token"
  } >"$dtmp"
  chmod 600 "$dtmp"
  mv -f "$dtmp" "$DASH_ENV"
}

dashboard_needs_build() {
  local stamp="$DASH_DIR/.next/BUILD_ID"
  [ -f "$stamp" ] || return 0
  [ -n "$(find "$DASH_DIR" \( -name node_modules -o -name .next -o -name test-results -o -name .env.local \) -prune -o \
    -type f -newer "$stamp" -print -quit 2>/dev/null)" ]
}

dashboard_running() {
  [ -f "$DASH_PID" ] || return 1
  local pid
  pid=$(cat "$DASH_PID" 2>/dev/null || true)
  [[ "$pid" =~ ^[0-9]+$ ]] || return 1
  kill -0 "$pid" 2>/dev/null
}

stop_dashboard() {
  if dashboard_running; then
    local pid i
    pid=$(cat "$DASH_PID" 2>/dev/null || true)
    kill "$pid" 2>/dev/null || true
    for i in $(seq 1 50); do
      kill -0 "$pid" 2>/dev/null || break
      sleep 0.1
    done
    rm -f "$DASH_PID"
    say "Dashboard stopped."
  else
    rm -f "$DASH_PID"
    say "Dashboard was not running."
  fi
}

dashboard_packages_ready() {
  [ -d "$DASH_DIR/node_modules" ] || return 1
  [ -f "$DASH_DIR/package-lock.json" ] || return 1
  [ -f "$DASH_DIR/node_modules/.package-lock.json" ] || return 1
  # A newer lockfile or a missing/invalid package tree needs npm ci.
  [ "$DASH_DIR/package-lock.json" -nt "$DASH_DIR/node_modules/.package-lock.json" ] && return 1
  (cd "$DASH_DIR" && npm ls --depth=0 >/dev/null 2>&1)
}

start_dashboard() {
  [ -f "$DASH_ENV" ] || die "Dashboard is not set up. Run: xcore setup"
  command -v npm >/dev/null 2>&1 || die "Node.js and npm are needed for the dashboard (Node 22 or newer)."
  load_env
  start_gateway || return 1
  if dashboard_running; then
    return 0
  fi
  if ! dashboard_packages_ready; then
    say "Installing dashboard packages (npm ci)..."
    (cd "$DASH_DIR" && npm ci) || die "Dashboard package install failed."
  fi
  if dashboard_needs_build; then
    say "Building the dashboard..."
    (cd "$DASH_DIR" && npm run build) || die "Dashboard build failed."
  fi
  local requested="${JARVIS_DASHBOARD_PORT:-3000}" port i
  port=$(choose_port "$requested" 3000)
  if [ "$port" != "$requested" ]; then
    printf 'xcore: port %s is busy; using dashboard port %s (saved in %s).\n' "$requested" "$port" "$ENV_FILE" >&2
    export JARVIS_DASHBOARD_PORT="$port"
    save_env_value JARVIS_DASHBOARD_PORT "$port"
  fi
  touch "$DASH_LOG"
  chmod 600 "$DASH_LOG"
  (
    cd "$DASH_DIR" || exit 1
    nohup node_modules/.bin/next start -H 127.0.0.1 -p "$port" >>"$DASH_LOG" 2>&1 </dev/null &
    echo $! >"$DASH_PID"
  )
  if ! command -v curl >/dev/null 2>&1; then
    sleep 2
    return 0
  fi
  for i in $(seq 1 100); do
    if curl -fsS -o /dev/null --max-time 1 "http://127.0.0.1:$port/" 2>/dev/null; then
      return 0
    fi
    sleep 0.1
  done
  say "Dashboard did not start. Last log lines:"
  tail -n 20 "$DASH_LOG" >&2 || true
  return 1
}

setup() {
  say "Project-X setup"
  say "Cloud-first assistant: an authorized cloud provider answers open questions, planning and agents."
  say "Without a provider, X runs offline with rules, memory, reminders, search and the deferred queue."
  say "Cloud kinds: groq, gemini, openrouter, cerebras, openai, anthropic, xai or custom (XCORE_CLOUD_KIND)."
  say "Required: cloud, dashboard, Telegram, MCP tools and morning brief,"
  say "Google accounts, backup and sync, encrypted relay, LAN HTTP, laptop tools and the second A10."
  say "Optional: embeddings, voice, local chat model (R1) and Linux coding worker. No GGUF is required."
  say "Press Enter at a prompt to stay offline and add the service later with: $LAUNCHER setup"
  say ""
  load_env
  mkdir -p "$DATA_DIR"
  chmod 700 "$DATA_DIR"
  REQUIRED_MISSING=()
  ask_key
  if [ -z "$GROQ_KEY" ]; then
    add_missing "cloud"
  fi
  ask_bot
  if [ -z "$BOT_TOKEN" ]; then
    say "Telegram not set up (required)."
    add_missing "telegram"
  fi
  ask_supabase
  if [ -z "$SUPABASE_URL" ] || [ -z "$SUPABASE_ANON_KEY" ] || [ -z "$OWNER_ID" ]; then
    say "Dashboard not set up (required)."
    add_missing "dashboard"
  fi
  ask_backup
  ask_embedding
  ask_voice
  ask_mcp
  ask_google
  ask_lan
  check_laptop_tools
  GATEWAY_PUBLIC_URL=""
  if [ -n "$SUPABASE_URL" ] && [ -n "$SUPABASE_ANON_KEY" ] && [ -n "$OWNER_ID" ]; then
    ask_gateway_public_url
  fi
  build_jarvis
  mkdir -p "$DATA_DIR"
  chmod 700 "$DATA_DIR"
  stop_dashboard >/dev/null 2>&1 || true
  stop_gateway >/dev/null 2>&1 || true
  write_env
  install_launcher
  start_gateway || die "Could not start the gateway."
  # start_gateway loads env.sh, which clears these managed names when empty.
  SUPABASE_URL="${SUPABASE_URL:-}"
  SUPABASE_ANON_KEY="${SUPABASE_ANON_KEY:-}"
  OWNER_ID="${OWNER_ID:-}"
  if is_running; then
    say "X is running in the background."
  else
    die "X did not answer after start."
  fi
  configure_after_start
  if [ -z "$GROQ_KEY" ] && [ -n "${ENV_FILE:-}" ]; then
    say "Cloud: not set up (required). Offline mode still works. Settings: $ENV_FILE (mode 600)."
  fi
  if [ -n "$BOT_TOKEN" ]; then
    say "Telegram: bot token saved. Pair your phone after setup with: xcore pair"
  fi
  local dashboard_on=""
  if [ -n "$SUPABASE_URL" ] && [ -n "$SUPABASE_ANON_KEY" ] && [ -n "$OWNER_ID" ]; then
    write_dashboard
    dashboard_on=1
    say "Dashboard settings: $DASH_ENV (mode 600). Gateway token: $DATA_DIR/dashboard-token.json (mode 600)."
    say "Dashboard host: Vercel (root directory dashboard). Set these Vercel variables:"
    say "  SUPABASE_URL, SUPABASE_ANON_KEY, OWNER_ID, JARVIS_GATEWAY_URL, JARVIS_GATEWAY_TOKEN"
    if [ -n "$GATEWAY_PUBLIC_URL" ]; then
      say "  Direct mode URL: $GATEWAY_PUBLIC_URL"
    else
      say "  Relay mode is on; add a public HTTPS gateway URL for direct mode."
    fi
    say "  Copy the token value from $DATA_DIR/dashboard-token.json. Keep it server-side."
    say "  Guide: $REPO/docs/VERCEL_DASHBOARD.md"
    local do_start=0 start_it=""
    if [ "${XCORE_DASHBOARD_START:-}" = "1" ]; then
      do_start=1
    elif [ "${XCORE_DASHBOARD_START:-}" = "0" ]; then
      do_start=0
    elif [ -t 0 ]; then
      read -r -p "Build and start the local dashboard preview now? [Y/n] " start_it || true
      case "$start_it" in
        "" | y | Y | yes | YES) do_start=1 ;;
      esac
    fi
    if [ "$do_start" = "1" ]; then
      if ! command -v npm >/dev/null 2>&1; then
        say "Dashboard preview needs Node.js 22+ and npm. Dashboard settings are saved (required)."
      elif start_dashboard; then
        load_env
        say "Local dashboard preview is running at http://127.0.0.1:${JARVIS_DASHBOARD_PORT:-3000}"
      else
        say "Dashboard preview did not start. Check $DASH_LOG, then run: xcore dashboard"
      fi
    else
      say "Start a local preview later with: xcore dashboard"
    fi
    say "New Supabase project: run both SQL files in the SQL editor first:"
    say "  $REPO/supabase/migrations/20261214000000_backup.sql"
    say "  $REPO/supabase/migrations/20261214010000_dashboard.sql"
  elif [ "$DASH_CLEAR" = "1" ]; then
    rm -f "$DASH_ENV" "$DASH_PID"
    say "Dashboard settings removed."
  fi
  verify_dashboard
  local reply
  reply=$(cd "$DATA_DIR" && "$JARVIS" chat "calculate 24 * 7" 2>&1 || true)
  if printf '%s' "$reply" | grep -q '"reply":"168"'; then
    say "Self-test passed: X answered 168."
  else
    say "Self-test warning: unexpected reply: $reply"
  fi
  finish_setup_summary
  say ""
  say "Next steps:"
  if [[ $LAUNCHER == */xcore-r1 ]]; then
    say "  $LAUNCHER  (chat, status, setup, stop, restart)"
    return 0
  fi
  say "  xcore            open chat"
  say "  xcore setup      change required services and settings"
  if [ -n "$dashboard_on" ]; then
    say "  xcore dashboard  start a local preview (use 'xcore dashboard stop' to stop)"
  fi
  say "  xcore status     check the gateway"
  say "  xcore diagnose   check dependencies and services"
  say "  xcore backup     write a private local archive"
  say "  xcore restore FILE  restore a saved local archive"
  say "  xcore doctor     check configured services and missing requirements"
}

format_chat() {
  if command -v python3 >/dev/null 2>&1; then
    python3 -c 'import json, sys
raw = sys.stdin.read()
try:
    print(json.loads(raw).get("reply", raw).rstrip())
except Exception:
    print(raw.rstrip())'
  else
    cat
  fi
}

format_command() {
  if command -v python3 >/dev/null 2>&1; then
    python3 -c 'import json, sys
raw = sys.stdin.read()
try:
    data = json.loads(raw)
except Exception:
    print(raw.rstrip())
    sys.exit(0)
def val(v):
    if v is None:
        return "none"
    if v is True:
        return "yes"
    if v is False:
        return "no"
    if isinstance(v, (dict, list)):
        return json.dumps(v)
    return str(v)
def show(v, indent=0):
    pad = "  " * indent
    if isinstance(v, dict):
        if not v:
            print(pad + "none")
            return
        for k, x in v.items():
            if isinstance(x, (dict, list)) and x:
                print(f"{pad}{k}:")
                show(x, indent + 1)
            else:
                print(f"{pad}{k}: {val(x)}")
    elif isinstance(v, list):
        for item in v:
            if isinstance(item, dict):
                parts = [f"{k}: {val(x)}" for k, x in item.items() if x not in (None, "", [], {})]
                print(f"{pad}- " + ", ".join(parts))
            else:
                print(f"{pad}- {val(item)}")
    else:
        print(pad + val(v))
if isinstance(data, dict) and isinstance(data.get("reply"), str):
    print(data["reply"].rstrip())
else:
    show(data)'
  else
    cat
  fi
}

show_cli() {
  local out=""
  if out=$(cd "$DATA_DIR" && "$JARVIS" "$@" 2>&1); then
    printf '%s\n' "$out" | format_command
  else
    say "X is not responding. Check: xcore status"
  fi
}

print_help() {
  say "Type a message to talk to X. Offline rules like \"calculate 24 * 7\" need no network."
  say "Commands: /status /tasks /reminders /nodes /jobs /doctor /help /exit"
}

open_chat() {
  [ -d "$DATA_DIR" ] && [ -f "$ENV_FILE" ] || die "Not set up yet. Run: bash $SELF"
  if needs_build; then
    build_jarvis
  fi
  mkdir -p "$DATA_DIR"
  chmod 700 "$DATA_DIR"
  start_gateway || die "Could not start the gateway."
  load_env
  if [ -n "${JARVIS_CLOUD_KEY:-}" ]; then
    (cd "$DATA_DIR" && "$JARVIS" cloud on >/dev/null 2>&1) || true
  fi
  say ""
  if [ -n "${JARVIS_CLOUD_KEY:-}" ]; then
    say "Project-X (X) is ready. Groq cloud is on."
  else
    say "Project-X (X) is ready, offline mode."
  fi
  print_help
  say ""
  local line
  while true; do
    printf 'X> '
    if ! IFS= read -r line; then
      echo
      break
    fi
    case "$line" in
      '')
        continue
        ;;
      /exit | /quit | /q)
        break
        ;;
      /help)
        print_help
        ;;
      /status)
        show_cli status
        ;;
      /tasks)
        show_cli tasks
        ;;
      /reminders)
        show_cli reminders list
        ;;
      /nodes)
        show_cli nodes
        ;;
      /jobs)
        show_cli jobs
        ;;
      /doctor)
        show_cli doctor
        ;;
      /*)
        say "Unknown command. Try /help."
        ;;
      *)
        local reply
        if reply=$(cd "$DATA_DIR" && "$JARVIS" chat "$line" 2>&1); then
          printf '%s' "$reply" | format_chat
        else
          say "X is not responding. Check: xcore status"
        fi
        ;;
    esac
  done
}

case "${1:-}" in
  "")
    if [ -f "$ENV_FILE" ] && [ -x "$LAUNCHER" ]; then
      install_launcher
      open_chat
    else
      setup
      open_chat
    fi
    ;;
  install | setup | configure)
    setup
    say "Run '$LAUNCHER' to open X."
    ;;
  open)
    open_chat
    ;;
  start)
    [ -f "$ENV_FILE" ] || die "Not set up yet. Run: xcore configure"
    start_gateway || die "Could not start the gateway."
    say "X started."
    ;;
  restart)
    stop_gateway || true
    start_gateway || die "Could not start the gateway."
    say "X restarted."
    ;;
  stop)
    stop_gateway
    ;;
  dashboard)
    [ -f "$ENV_FILE" ] || die "Not set up yet. Run: xcore setup"
    case "${2:-}" in
      stop)
        stop_dashboard
        ;;
      "" | start)
        if needs_build; then
          build_jarvis
        fi
        start_dashboard || die "Could not start the dashboard."
        load_env
        say "Dashboard is running at http://127.0.0.1:${JARVIS_DASHBOARD_PORT:-3000}"
        ;;
      *)
        die "Usage: xcore dashboard [start|stop]"
        ;;
    esac
    ;;
  diagnose | doctor)
    [ -f "$ENV_FILE" ] || die "Not set up yet. Run: xcore configure"
    if needs_build; then
      build_jarvis
    fi
    start_gateway || die "Could not start the gateway."
    load_env
    (cd "$DATA_DIR" && "$JARVIS" doctor)
    ;;
  verify-cloud)
    [ -f "$ENV_FILE" ] || die "Not set up yet. Run: xcore configure"
    if needs_build; then
      build_jarvis
    fi
    load_env
    shift
    (cd "$DATA_DIR" && "$JARVIS" verify-cloud "$@")
    ;;
  check)
    [ -f "$ENV_FILE" ] || die "Not set up yet. Run: xcore configure"
    if needs_build; then
      build_jarvis
    fi
    load_env
    (cd "$DATA_DIR" && "$JARVIS" check)
    ;;
  backup)
    [ -f "$ENV_FILE" ] || die "Not set up yet. Run: xcore configure"
    if needs_build; then
      build_jarvis
    fi
    start_gateway || die "Could not start the gateway."
    load_env
    mkdir -p "$DATA_DIR/backups"
    chmod 700 "$DATA_DIR/backups"
    backup_file="${2:-$DATA_DIR/backups/jarvis-$(date +%Y%m%d-%H%M%S).json}"
    tmp="$backup_file.tmp"
    (cd "$DATA_DIR" && "$JARVIS" migrate-export) >"$tmp" || { rm -f "$tmp"; die "Backup failed."; }
    chmod 600 "$tmp"
    mv -f "$tmp" "$backup_file"
    say "Private local backup written: $backup_file"
    say "Keep it mode 600. It contains personal data, not credentials or vault values."
    ;;
  restore)
    [ -f "$ENV_FILE" ] || die "Not set up yet. Run: xcore configure"
    backup_file="${2:-}"
    [ -n "$backup_file" ] && [ -f "$backup_file" ] || die "Usage: xcore restore /path/to/backup.json"
    if needs_build; then
      build_jarvis
    fi
    start_gateway || die "Could not start the gateway."
    load_env
    (cd "$DATA_DIR" && "$JARVIS" migrate-import "$backup_file")
    say "Restore completed from: $backup_file"
    say "Pending work is kept as cancelled history. Reauthorize credentials and review tasks before use."
    ;;
  update)
    [ -f "$ENV_FILE" ] || die "Not set up yet. Run: xcore setup"
    dash_was_running=0
    if dashboard_running; then
      dash_was_running=1
      stop_dashboard >/dev/null 2>&1 || true
    fi
    if [ -d "$REPO/.git" ]; then
      say "Updating the source checkout with a fast-forward pull."
      git -C "$REPO" pull --ff-only
      build_jarvis
    elif [ -x "$JARVIS" ] && [ ! -f "$REPO/Cargo.toml" ]; then
      say "This is an extracted release package. Extract the newer package and run its install-linux.sh; your data in $DATA_DIR is kept."
      exit 0
    else
      die "Cannot update: neither a git checkout nor a prebuilt package was found."
    fi
    stop_gateway || true
    start_gateway || die "Could not start the gateway after update."
    if [ "$dash_was_running" = "1" ]; then
      start_dashboard || say "Dashboard did not restart. Run: xcore dashboard"
    fi
    say "Update finished. Data and settings were kept."
    ;;
  uninstall)
    stop_gateway || true
    stop_dashboard >/dev/null 2>&1 || true
    rm -f "$LAUNCHER"
    if [ "${2:-}" = "--purge" ]; then
      rm -rf "$DATA_DIR"
      say "Removed the launcher and $DATA_DIR"
    else
      say "Removed the launcher. Personal data is kept in: $DATA_DIR"
      say "Run 'xcore uninstall --purge' to delete that private data too."
    fi
    ;;
  chat)
    if [ "$#" -eq 1 ]; then
      open_chat
      exit 0
    fi
    shift
    [ -f "$ENV_FILE" ] || die "Not set up yet. Run: xcore configure"
    if needs_build; then
      build_jarvis
    fi
    start_gateway || die "Could not start the gateway."
    load_env
    chat_out=""
    if chat_out=$(cd "$DATA_DIR" && "$JARVIS" chat "$@" 2>&1); then
      printf '%s\n' "$chat_out" | format_chat
    else
      printf '%s\n' "$chat_out" >&2
      exit 1
    fi
    ;;
  *)
    [ -f "$ENV_FILE" ] || die "Not set up yet. Run: xcore configure"
    if needs_build; then
      build_jarvis
    fi
    if [ "$1" != "status" ]; then
      start_gateway || die "Could not start the gateway."
    fi
    load_env
    case "${1:-}" in
      status | doctor | tasks | reminders | nodes | jobs | providers)
        if [ "${1:-}" = nodes ] && [ "${2:-}" = test ]; then
          show_cli nodes test
        else
          show_cli "$@"
        fi
        ;;
      nodes)
        show_cli "$@"
        ;;
      models | agents | workflows)
        show_cli "$@"
        ;;
      sync)
        if [ "${2:-}" = status ]; then show_cli "$@"; else (cd "$DATA_DIR" && "$JARVIS" "$@"); fi
        ;;
      google)
        if [ "${2:-}" = "accounts" ]; then show_cli "$@"; else (cd "$DATA_DIR" && "$JARVIS" "$@"); fi
        ;;
      voice)
        if [ "${2:-}" = "status" ]; then show_cli "$@"; else (cd "$DATA_DIR" && "$JARVIS" "$@"); fi
        ;;
      *)
        (cd "$DATA_DIR" && "$JARVIS" "$@")
        ;;
    esac
    ;;
esac
