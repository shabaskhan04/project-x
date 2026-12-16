#!/usr/bin/env bash
# Project-X one-command setup and launcher for Linux.
#
#   bash xcore.sh           set up on first run, then open X
#   bash xcore.sh setup     change the Groq key or settings
#   xcore                   open X (command installed by setup)
#   xcore status            pass a command to the jarvis CLI
#   xcore stop | restart    stop or restart the background gateway
#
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
BIN_DIR="$HOME/.local/bin"
LAUNCHER="$BIN_DIR/xcore"
if [ -x "$REPO/jarvis" ] && [ ! -f "$REPO/Cargo.toml" ]; then
  JARVIS="$REPO/jarvis"
else
  JARVIS="$REPO/target/debug/jarvis"
fi
GROQ_KEY=""
GROQ_MODEL=""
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
  while true; do
    if [ -n "${XCORE_GROQ_KEY:-}" ]; then
      key="$XCORE_GROQ_KEY"
    elif [ -t 0 ]; then
      read -r -s -p "Groq API key (hidden, press Enter to skip cloud): " key
      echo
    else
      read -r key || true
    fi
    key=${key//[[:space:]]/}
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

write_env() {
  local tmp="$DATA_DIR/.env.sh.tmp"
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
  } >"$tmp"
  chmod 600 "$tmp"
  mv -f "$tmp" "$ENV_FILE"
}

load_env() {
  if [ -f "$ENV_FILE" ]; then
    set -a
    # shellcheck disable=SC1090
    . "$ENV_FILE"
    set +a
  fi
}

is_running() {
  [ -d "$DATA_DIR" ] && [ -x "$JARVIS" ] || return 1
  (cd "$DATA_DIR" && "$JARVIS" status >/dev/null 2>&1)
}

choose_port() {
  local requested=$1 port=""
  if command -v python3 >/dev/null 2>&1; then
    port=$(python3 - "$requested" <<'PY' || true
import socket, sys
try:
    start = int(sys.argv[1])
except ValueError:
    start = 8765
if not 1 <= start <= 65535:
    start = 8765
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

save_port() {
  local port=$1 tmp="$DATA_DIR/.env.sh.tmp"
  [ -f "$ENV_FILE" ] || return 0
  grep -v '^export JARVIS_PORT=' "$ENV_FILE" >"$tmp" || true
  printf 'export JARVIS_PORT=%s\n' "$port" >>"$tmp"
  chmod 600 "$tmp"
  mv -f "$tmp" "$ENV_FILE"
}

start_gateway() {
  mkdir -p "$DATA_DIR"
  chmod 700 "$DATA_DIR"
  if is_running; then
    return 0
  fi
  [ -x "$JARVIS" ] || build_jarvis
  load_env
  local requested="${JARVIS_PORT:-8765}" port
  port=$(choose_port "$requested")
  if [ "$port" != "$requested" ]; then
    printf 'xcore: port %s is busy; using HTTP port %s (saved in %s).\n' "$requested" "$port" "$ENV_FILE" >&2
    export JARVIS_PORT="$port"
    save_port "$port"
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
  if [ -f "$PID_FILE" ]; then
    local pid
    pid=$(cat "$PID_FILE" 2>/dev/null || true)
    if [[ "$pid" =~ ^[0-9]+$ ]] && kill "$pid" 2>/dev/null; then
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
    printf '#!/usr/bin/env bash\n'
    printf 'if [ -z "${XCORE_HOME:-}" ]; then export XCORE_HOME=%q; fi\n' "$DATA_DIR"
    printf 'exec'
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

setup() {
  say "Project-X setup"
  say "X answers offline for rules, memory and reminders. Groq answers open questions when online."
  say ""
  ask_key
  build_jarvis
  mkdir -p "$DATA_DIR"
  chmod 700 "$DATA_DIR"
  write_env
  install_launcher
  stop_gateway >/dev/null 2>&1 || true
  start_gateway || die "Could not start the gateway."
  if is_running; then
    say "X is running in the background."
  else
    die "X did not answer after start."
  fi
  if [ -n "$GROQ_KEY" ]; then
    say "Cloud: on with Groq (policy always). Settings: $ENV_FILE (mode 600)."
    say "Unanswered questions go to Groq. Vault values never leave this machine."
  else
    say "Cloud: off. Settings: $ENV_FILE (mode 600)."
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
  say "  xcore            open chat"
  say "  xcore configure  change the Groq key or cloud mode"
  say "  xcore status     check the gateway"
  say "  xcore diagnose   check dependencies and services"
  say "  xcore backup     write a private local archive"
  say "  xcore restore FILE  restore a saved local archive"
  say "  Telegram: set JARVIS_BOT_TOKEN in $ENV_FILE, then run: xcore restart"
  say "  Dashboard, backups and MCP: see SETUP.md"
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
    say "Project-X (X) is ready, online with Groq."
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
    say "Run 'xcore' to open X."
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
    [ -f "$ENV_FILE" ] || die "Not set up yet. Run: xcore configure"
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
    say "Update finished. Data and settings were kept."
    ;;
  uninstall)
    stop_gateway || true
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
