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
# Setup asks for the optional services: Groq cloud key, Telegram bot token
# and Supabase dashboard settings. Press Enter to skip any of them.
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
BOT_TOKEN=""
SUPABASE_URL=""
SUPABASE_ANON_KEY=""
OWNER_ID=""
GATEWAY_PUBLIC_URL=""
DASH_CLEAR=0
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

ask_key() {
  local key="" model="" tmp="" code=""
  local current="${JARVIS_CLOUD_KEY:-}" current_model="${JARVIS_CLOUD_MODEL:-$DEFAULT_MODEL}"
  while true; do
    if [ -n "${XCORE_GROQ_KEY:-}" ]; then
      key="$XCORE_GROQ_KEY"
    elif [ -t 0 ]; then
      if [ -n "$current" ]; then
        read -r -s -p "Groq API key (hidden, Enter keeps saved key, type 'off' to skip): " key
      else
        read -r -s -p "Groq API key (hidden, press Enter to skip cloud): " key
      fi
      echo
    else
      read -r key || true
    fi
    key=${key//[[:space:]]/}
    if [ -z "$key" ] && [ -n "$current" ]; then
      GROQ_KEY="$current"
      GROQ_MODEL="$current_model"
      say "Keeping the saved Groq key. Model: $GROQ_MODEL"
      return 0
    fi
    if [ "$key" = "off" ] || [ "$key" = "OFF" ] || [ "$key" = "none" ]; then
      key=""
    fi
    if [ -z "$key" ]; then
      GROQ_KEY=""
      GROQ_MODEL=""
      say "Cloud is off. Local rules, memory and reminders still work."
      return 0
    fi
    if ! [[ "$key" =~ ^[A-Za-z0-9_-]+$ ]]; then
      say "That key has unexpected characters. Paste only the Groq key."
      key=""
      if [ ! -t 0 ] || [ -n "${XCORE_GROQ_KEY:-}" ]; then
        GROQ_KEY=""
        GROQ_MODEL=""
        return 0
      fi
      continue
    fi
    tmp=$(mktemp)
    code=$(printf 'header = "Authorization: Bearer %s"\n' "$key" |
      curl -sS --max-time 15 -K - -o "$tmp" -w '%{http_code}' \
        https://api.groq.com/openai/v1/models 2>/dev/null || true)
    if [ "$code" = "200" ]; then
      model=$(pick_model "$tmp")
      [ -n "$model" ] || model="$DEFAULT_MODEL"
      rm -f "$tmp"
      GROQ_KEY="$key"
      GROQ_MODEL="$model"
      say "Groq key accepted. Model: $model"
      return 0
    fi
    rm -f "$tmp"
    if [ "$code" = "401" ] || [ "$code" = "403" ]; then
      say "Groq rejected that key (HTTP $code)."
      key=""
      if [ ! -t 0 ] || [ -n "${XCORE_GROQ_KEY:-}" ]; then
        GROQ_KEY=""
        GROQ_MODEL=""
        return 0
      fi
      continue
    fi
    model="${XCORE_GROQ_MODEL:-$DEFAULT_MODEL}"
    say "Could not verify the key now (HTTP ${code:-no response}). Keeping it with model $model."
    GROQ_KEY="$key"
    GROQ_MODEL="$model"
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
      read -r -s -p "Telegram bot token (optional, hidden, Enter keeps current, type 'off' to clear): " token
    else
      read -r -s -p "Telegram bot token (optional, hidden, press Enter to skip): " token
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
    say "Dashboard (optional): needs a Supabase project with one owner Auth user."
  fi
  while true; do
    read -r -p "Supabase project URL (Enter skips, type 'off' to clear): " input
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
        say "Dashboard is off. Add it later with: xcore setup"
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
  local tmp="$DATA_DIR/.env.sh.tmp" extras=""
  if [ -f "$ENV_FILE" ]; then
    extras=$(grep -vE '^export (JARVIS_CLOUD_(PROFILE|KEY|MODEL|POLICY|PROBE_A|PROBE_B|TIMEOUT_MS|TOKENS|MICROS|CALL_MICROS)|JARVIS_BOT_TOKEN|JARVIS_PORT|JARVIS_DASHBOARD_PORT)=' "$ENV_FILE" 2>/dev/null |
      grep -v -e '^# Project-X local settings' -e '^# Edit limits below' || true)
  fi
  {
    say "# Project-X local settings. Private: do not commit or share."
    say "# Edit limits below, then run: xcore restart"
    if [ -n "$GROQ_KEY" ]; then
      printf 'export JARVIS_CLOUD_PROFILE=groq\n'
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
      JARVIS_DASHBOARD_PORT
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
      read -r -p "Public HTTPS gateway URL for the Vercel dashboard (Enter skips direct mode): " input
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
  say "X answers offline for rules, memory and reminders. Groq answers open questions when cloud is on."
  say "Press Enter to skip any optional part. Change them later with: $LAUNCHER setup"
  say ""
  load_env
  ask_key
  ask_bot
  ask_supabase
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
  if is_running; then
    say "X is running in the background."
  else
    die "X did not answer after start."
  fi
  if [ -n "$GROQ_KEY" ]; then
    say "Cloud: on with Groq (policy always). Settings: $ENV_FILE (mode 600)."
    say "Open questions go to Groq. Vault values never leave this machine."
  else
    say "Cloud: off. Settings: $ENV_FILE (mode 600)."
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
      say "  No public HTTPS gateway URL yet: set JARVIS_GATEWAY_URL in Vercel to a tunnel URL."
    fi
    say "  Copy the token value from $DATA_DIR/dashboard-token.json. Keep it server-side."
    say "  Guide: $REPO/docs/VERCEL_DASHBOARD.md"
    local do_start=0 start_it=""
    if [ -t 0 ]; then
      read -r -p "Build and start a local preview now? [y/N] " start_it || true
      case "$start_it" in
        y | Y | yes | YES) do_start=1 ;;
      esac
    elif [ "${XCORE_DASHBOARD_START:-}" = "1" ]; then
      do_start=1
    fi
    if [ "$do_start" = "1" ]; then
      if start_dashboard; then
        load_env
        say "Local dashboard preview is running at http://127.0.0.1:${JARVIS_DASHBOARD_PORT:-3000}"
      else
        say "Dashboard did not start. Check $DASH_LOG, then run: xcore dashboard"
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
  local reply
  reply=$(cd "$DATA_DIR" && "$JARVIS" chat "calculate 24 * 7" 2>&1 || true)
  if printf '%s' "$reply" | grep -q '"reply":"168"'; then
    say "Self-test passed: X answered 168."
  else
    say "Self-test warning: unexpected reply: $reply"
  fi
  say ""
  say "Next steps:"
  if [[ $LAUNCHER == */xcore-r1 ]]; then
    say "  $LAUNCHER  (chat, status, setup, stop, restart)"
    return 0
  fi
  say "  xcore            open chat"
  say "  xcore setup      change Groq, Telegram or dashboard settings"
  if [ -n "$dashboard_on" ]; then
    say "  xcore dashboard  start a local preview (use 'xcore dashboard stop' to stop)"
  fi
  say "  xcore status     check the gateway"
  say "  xcore diagnose   check dependencies and services"
  say "  xcore backup     write a private local archive"
  say "  xcore restore FILE  restore a saved local archive"
  say "  MCP tools: see SETUP.md"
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

print_help() {
  say "Type a message to talk to X. Offline rules like \"calculate 24 * 7\" need no network."
  say "Commands: /status /tasks /reminders /doctor /help /exit"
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
        (cd "$DATA_DIR" && "$JARVIS" status) || say "X is not responding."
        ;;
      /tasks)
        (cd "$DATA_DIR" && "$JARVIS" tasks) || say "X is not responding."
        ;;
      /reminders)
        (cd "$DATA_DIR" && "$JARVIS" reminders list) || say "X is not responding."
        ;;
      /doctor)
        (cd "$DATA_DIR" && "$JARVIS" doctor) || say "X is not responding."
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
    (cd "$DATA_DIR" && "$JARVIS" chat "$@")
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
    (cd "$DATA_DIR" && "$JARVIS" "$@")
    ;;
esac
