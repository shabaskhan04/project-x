#!/system/bin/sh
# Project X interactive first-time setup wizard.
#
# This script is POSIX sh so it runs with Android /system/bin/sh (mksh),
# dash and bash. Run it with `sh setup-wizard.sh` (no bash is required).
#
# The first question is always the device role:
#   1) X Core  - Primary
#   2) X Cortex - Secondary
#
# Primary setup collects owner preferences and an AI provider (or skips it).
# In a source checkout it hands off to xcore.sh setup. In an installed
# Primary package it configures the installed gateway through the jarvis CLI
# and does not need a source checkout. Secondary setup never asks for cloud
# credentials; it configures cortexd, pairing identity and resource limits only.
set -eu
umask 077

SELF_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
REPO=$(CDPATH= cd -- "$SELF_DIR/.." && pwd)

# Source checkout: repository root has Cargo.toml and xcore.sh.
SOURCE_CHECKOUT=0
if [ -f "$REPO/Cargo.toml" ] && [ -f "$REPO/xcore.sh" ]; then
  SOURCE_CHECKOUT=1
fi

# Installed package detection. Primary lives in <root>/current with a parent
# <root>; Cortex lives directly in <prefix> beside cortexd and cortex.env.
CORTEX_DIR=""
if [ -x "$SELF_DIR/cortexd" ] || [ -f "$SELF_DIR/cortex.env" ]; then
  CORTEX_DIR="$SELF_DIR"
fi
PRIMARY_ROOT=""
INSTALLED_PRIMARY=0
if [ "$SOURCE_CHECKOUT" = "0" ] && [ "$CORTEX_DIR" = "" ]; then
  case "$SELF_DIR" in
    */current|*/release-*)
      PRIMARY_ROOT=$(CDPATH= cd -- "$SELF_DIR/.." && pwd)
      INSTALLED_PRIMARY=1
      ;;
    *)
      PRIMARY_ROOT="$SELF_DIR"
      ;;
  esac
fi

DATA_DIR="${XCORE_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/project-x}"
if [ "$SOURCE_CHECKOUT" = "0" ] && [ "$CORTEX_DIR" = "" ] && [ -n "$PRIMARY_ROOT" ]; then
  DATA_DIR="${XCORE_HOME:-$PRIMARY_ROOT}"
fi
PROFILE="$DATA_DIR/wizard.env"

say() { printf '%s\n' "$*"; }
die() { printf 'setup-wizard: %s\n' "$*" >&2; exit 1; }

# POSIX single-quote escaping for shell assignment lines.
sq() {
  printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"
}

ask() {
  _prompt=$1
  _default=${2:-}
  _answer=""
  if [ -t 0 ]; then
    if [ -n "$_default" ]; then
      printf '%s [%s]: ' "$_prompt" "$_default" >&2
    else
      printf '%s: ' "$_prompt" >&2
    fi
    IFS= read -r _answer || _answer=""
  fi
  printf '%s' "${_answer:-$_default}"
}

ask_secret() {
  _prompt=$1
  _answer=""
  if [ -t 0 ]; then
    printf '%s' "$_prompt" >&2
    _echo_off=0
    if command -v stty >/dev/null 2>&1 && stty -echo 2>/dev/null; then _echo_off=1; fi
    IFS= read -r _answer || _answer=""
    if [ "$_echo_off" = "1" ]; then stty echo 2>/dev/null || true; fi
    printf '\n' >&2
  else
    IFS= read -r _answer || _answer=""
  fi
  printf '%s' "$_answer"
}

yes_no() {
  _prompt=$1
  _default=${2:-n}
  _answer=$(ask "$_prompt (y/n)" "$_default")
  case "$_answer" in y|Y|yes|YES) return 0 ;; *) return 1 ;; esac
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
  mem_total=""
  mem_avail=""
  if [ -r /proc/meminfo ]; then
    mem_total=$(awk '/^MemTotal:/ {print int($2/1024)}' /proc/meminfo 2>/dev/null || true)
    mem_avail=$(awk '/^MemAvailable:/ {print int($2/1024)}' /proc/meminfo 2>/dev/null || true)
  fi
  say "  RAM total / available: ${mem_total:-unknown} MB / ${mem_avail:-unknown} MB"
  probe_dir="$HOME"
  [ -d "$DATA_DIR" ] && probe_dir="$DATA_DIR"
  storage=""
  if command -v df >/dev/null 2>&1; then
    storage=$(df -Pk "$probe_dir" 2>/dev/null | awk 'NR==2 {printf "%s MB available of %s MB", int($4/1024), int($2/1024)}' || true)
  fi
  say "  Storage: ${storage:-unknown}"
  if [ "$(id -u)" = "0" ]; then say "  Root: yes"; else say "  Root: no"; fi
  if [ -n "${PREFIX:-}" ] && [ -d "${PREFIX:-}" ]; then
    say "  Termux: yes ($PREFIX)"
  elif command -v termux-info >/dev/null 2>&1; then
    say "  Termux: yes"
  else
    say "  Termux: not detected"
  fi
  net="unreachable"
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
  tmp="$DATA_DIR/.wizard.tmp"
  {
    printf '# Project X setup wizard profile. Private, mode 600. No API keys.\n'
    for line in "$@"; do
      printf '%s\n' "$line"
    done
  } >"$tmp"
  chmod 600 "$tmp"
  mv -f "$tmp" "$PROFILE"
}

append_env() {
  file=$1
  line=$2
  key=$3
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
  file=$1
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

find_jarvis() {
  if [ -x "$SELF_DIR/jarvis" ]; then printf '%s' "$SELF_DIR/jarvis"; return 0; fi
  if [ -x "$SELF_DIR/jarvis-cli" ]; then printf '%s' "$SELF_DIR/jarvis-cli"; return 0; fi
  if [ -n "$PRIMARY_ROOT" ] && [ -x "$PRIMARY_ROOT/current/jarvis" ]; then
    printf '%s' "$PRIMARY_ROOT/current/jarvis"; return 0
  fi
  if command -v jarvis >/dev/null 2>&1; then command -v jarvis; return 0; fi
  return 1
}

# Apply owner/provider/routing settings to an installed Primary package.
# Uses the installed jarvis CLI; no source checkout or xcore.sh is required.
configure_packaged_primary() {
  root=$1
  jarvis=$2
  cloud_configured=$3
  key=$4
  model=$5
  overrides=$6
  started=0
  if ! (cd "$root" && "$jarvis" status >/dev/null 2>&1); then
    (cd "$root" && "$jarvis" serve >>"$root/wizard-gateway.log" 2>&1 & echo $! >"$root/wizard-server.pid")
    started=1
    i=0
    while [ "$i" -lt 50 ]; do
      if (cd "$root" && "$jarvis" status >/dev/null 2>&1); then break; fi
      sleep 1
      i=$((i + 1))
    done
    if ! (cd "$root" && "$jarvis" status >/dev/null 2>&1); then
      say "The installed gateway did not start. See $root/wizard-gateway.log"
      rm -f "$root/wizard-server.pid"
      return 1
    fi
  fi
  if [ "$cloud_configured" = "1" ]; then
    saved=0
    if [ "$PROVIDER_KIND" = "custom" ]; then
      if (cd "$root" && printf '%s' "$key" | "$jarvis" providers add "$PROVIDER_PROFILE" "$PROVIDER_KIND" "$model" "$PROVIDER_URL" --key >/dev/null 2>&1); then
        saved=1
      fi
    else
      if (cd "$root" && printf '%s' "$key" | "$jarvis" providers add "$PROVIDER_PROFILE" "$PROVIDER_KIND" "$model" --key >/dev/null 2>&1); then
        saved=1
      fi
    fi
    if [ "$saved" = "1" ]; then
      say "Provider saved in the gateway provider manager: $PROVIDER_PROFILE ($PROVIDER_KIND), model $model."
    else
      say "Could not save the provider. Check the installed gateway and run the wizard again."
    fi
    set --
    if [ -n "$overrides" ]; then
      while IFS='|' read -r rname rmodel; do
        [ -n "$rname" ] || continue
        set -- "$@" "$rname=$rmodel"
      done <<EOF
$overrides
EOF
    fi
    if (cd "$root" && "$jarvis" routing set automatic "$@" >/dev/null 2>&1); then
      say "Routing saved: mode automatic."
    else
      say "Could not save the routing mode."
    fi
    if (cd "$root" && "$jarvis" cloud on >/dev/null 2>&1); then
      say "Cloud: on with $PROVIDER_LABEL."
    else
      say "Cloud switch did not turn on."
    fi
  fi
  if (cd "$root" && "$jarvis" doctor >/dev/null 2>&1); then
    say "Doctor check completed."
  else
    say "Doctor reported issues; review the output above."
  fi
  if [ "$started" = "1" ]; then
    pid=$(cat "$root/wizard-server.pid" 2>/dev/null || true)
    case "$pid" in
      ''|*[!0-9]*) ;;
      *) kill "$pid" 2>/dev/null || true ;;
    esac
    rm -f "$root/wizard-server.pid"
    say "Temporary setup gateway stopped. The boot service starts the gateway after reboot or run: $root/current/boot.sh"
  fi
  return 0
}

primary_setup() {
  say ""
  hardware_report
  say ""
  say "Step 2 - Owner configuration"
  owner=$(ask "Owner name" "${USER:-Owner}")
  assistant=$(ask "Assistant display name" "X")
  tz=$(ask "Timezone (IANA name, for example Asia/Kolkata)" "${TZ:-UTC}")
  lang=$(ask "Preferred language code" "en")
  say "Optional owner PIN for locally confirmed actions. Leave empty to skip."
  pin=$(ask_secret "Owner PIN (hidden, optional): ")
  pin_hash=""
  if [ -n "$pin" ]; then
    pin_confirm=$(ask_secret "Repeat owner PIN: ")
    if [ "$pin" != "$pin_confirm" ]; then die "PINs did not match."; fi
    pin_hash=$(printf '%s' "$pin" | sha256sum | awk '{print $1}')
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
  choice=$(ask "Select a provider number" "0")
  key=""
  model=""
  cloud_configured=0
  test_authorized=0
  PROVIDER_LABEL=""
  PROVIDER_KIND=""
  PROVIDER_PROFILE=""
  PROVIDER_URL=""
  PROVIDER_MODELS=""
  PROVIDER_STYLE=""
  if [ "$choice" != "0" ] && [ -n "$choice" ]; then
    provider_meta "$choice" || die "Unknown provider number: $choice"
    if [ "$PROVIDER_KIND" = "custom" ]; then
      PROVIDER_URL=$(ask "Custom endpoint URL (https://.../v1/chat/completions or loopback http://127.0.0.1:PORT/...)" "")
      [ -n "$PROVIDER_URL" ] || die "A custom endpoint URL is required."
      case "$PROVIDER_URL" in
        https://*|http://127.0.0.1:*|http://\[::1\]:*) ;;
        *) die "Custom endpoint must use https:// or loopback http://127.0.0.1:PORT." ;;
      esac
      PROVIDER_MODELS="${PROVIDER_URL%/chat/completions}/models"
    fi
    key=$(ask_secret "$PROVIDER_LABEL API key (hidden, never printed or saved in git): ")
    key=$(printf '%s' "$key" | tr -d '[:space:]')
    if [ -z "$key" ]; then
      say "No key entered. Skipping AI provider configuration."
    else
      tmp=$(mktemp)
      code=""
      if command -v curl >/dev/null 2>&1; then
        if [ "$PROVIDER_STYLE" = "anthropic" ]; then
          code=$(printf 'header = "x-api-key: %s"\nheader = "anthropic-version: 2023-06-01"\n' "$key" |
            curl -sS --max-time 15 -K - -o "$tmp" -w '%{http_code}' "$PROVIDER_MODELS" 2>/dev/null || true)
        else
          code=$(printf 'header = "Authorization: Bearer %s"\n' "$key" |
            curl -sS --max-time 15 -K - -o "$tmp" -w '%{http_code}' "$PROVIDER_MODELS" 2>/dev/null || true)
        fi
      fi
      if [ "$code" = "200" ]; then
        models=$(list_models "$tmp")
        rm -f "$tmp"
        count=$(printf '%s\n' "$models" | awk 'NF {n++} END {print n+0}')
        if [ "$count" -gt 0 ]; then
          say "Discovered $count models. First 15 shown:"
          printf '%s\n' "$models" | awk 'NF {n++; if (n <= 15) print "  " n ") " $0}'
          pick=$(ask "Model number, or paste a manual model ID, or leave empty to cancel" "")
          case "$pick" in
            ''|*[!0-9]*) model="$pick" ;;
            *)
              if [ "$pick" -ge 1 ] && [ "$pick" -le "$count" ]; then
                model=$(printf '%s\n' "$models" | awk -v n="$pick" 'NF {c++; if (c == n) {print; exit}}')
              else
                model="$pick"
              fi
              ;;
          esac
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
          if [ -z "$code" ]; then
            say "curl is not available or the provider did not answer. Enter the model ID manually."
          else
            say "Could not verify the key or discover models now (HTTP $code)."
          fi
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
        tok=$(ask "Daily token limit (0 = unlimited)" "50000")
        mic=$(ask "Daily cost limit in micro-units of account currency (0 = unlimited; 1000000 = 1 unit)" "2000000")
        call=$(ask "Per-call cost limit in micro-units (0 = unlimited)" "250000")
        export XCORE_CLOUD_TOKENS="$tok" XCORE_CLOUD_MICROS="$mic" XCORE_CLOUD_CALL_MICROS="$call"
        export JARVIS_CLOUD_TOKENS="$tok" JARVIS_CLOUD_MICROS="$mic" JARVIS_CLOUD_CALL_MICROS="$call"
      fi
    fi
  else
    say "AI configuration skipped. You can add providers later in the dashboard or with xcore setup."
  fi

  say ""
  say "Step 4 - Intelligence configuration"
  overrides=""
  if [ "$cloud_configured" = "1" ]; then
    if yes_no "Use one model ($model) for all compatible tasks?" "y"; then
      say "One default model will be used. Individual model overrides are optional."
    else
      say "Enter an optional override per role. Leave empty to use $model."
      for role in conversation reasoning tools coding; do
        role_value=$(ask "Model for $role" "")
        if [ -n "$role_value" ]; then
          rname=$(printf '%s' "$role" | tr 'a-z' 'A-Z')
          overrides="${overrides}${rname}|${role_value}
"
        fi
      done
    fi
    say "Embeddings use the existing optional embedding provider (offline or cloud) configured in the next steps."
    say "Agents and workflows follow the same provider manager; agent-specific overrides can be set in the dashboard later."
  fi

  profile_lines=""
  add_profile_line() { profile_lines="${profile_lines}$1
"; }

  say ""
  if [ "$SOURCE_CHECKOUT" = "1" ]; then
    say "Step 5/6 - Integrations, startup and service setup"
    say "The existing guided setup now collects Telegram, dashboard (Supabase), backup, embeddings, voice, MCP, Google and LAN settings, then writes startup scripts."
    if [ "$cloud_configured" = "1" ]; then
      export XCORE_CLOUD_KIND="$PROVIDER_KIND" XCORE_CLOUD_KEY="$key" XCORE_CLOUD_MODEL="$model"
      if [ "$PROVIDER_KIND" = "custom" ]; then export XCORE_CLOUD_URL="$PROVIDER_URL"; fi
    fi
    export XCORE_DASHBOARD_START="${XCORE_DASHBOARD_START:-0}"
    add_profile_line "export XCORE_OWNER_NAME=$(sq "$owner")"
    add_profile_line "export XCORE_ASSISTANT_NAME=$(sq "$assistant")"
    add_profile_line "export XCORE_TIMEZONE=$(sq "$tz")"
    add_profile_line "export XCORE_LANGUAGE=$(sq "$lang")"
    [ -n "$pin_hash" ] && add_profile_line "export XCORE_OWNER_PIN_SHA256=$pin_hash"
    if [ -f "$REPO/xcore.sh" ]; then
      bash "$REPO/xcore.sh" setup || die "Primary setup did not finish."
    fi
    write_profile "$profile_lines"
    if [ -f "$DATA_DIR/env.sh" ]; then
      append_env "$DATA_DIR/env.sh" "export XCORE_OWNER_NAME=$(sq "$owner")" "XCORE_OWNER_NAME"
      append_env "$DATA_DIR/env.sh" "export XCORE_ASSISTANT_NAME=$(sq "$assistant")" "XCORE_ASSISTANT_NAME"
      append_env "$DATA_DIR/env.sh" "export XCORE_TIMEZONE=$(sq "$tz")" "XCORE_TIMEZONE"
      append_env "$DATA_DIR/env.sh" "export XCORE_LANGUAGE=$(sq "$lang")" "XCORE_LANGUAGE"
      if [ -n "$overrides" ]; then
        while IFS='|' read -r rname rmodel; do
          [ -n "$rname" ] || continue
          append_env "$DATA_DIR/env.sh" "export ${rname}=$(sq "$rmodel")" "$rname"
        done <<EOF
$overrides
EOF
      fi
    fi
  else
    packaged_root="$PRIMARY_ROOT"
    if [ "$INSTALLED_PRIMARY" != "1" ] || [ ! -x "$packaged_root/current/jarvis" ]; then
      die "The Primary package is not installed. Run sh install.sh as root first, then run sh $packaged_root/current/setup-wizard.sh."
    fi
    jarvis=$(find_jarvis) || die "The installed jarvis CLI was not found."
    say "Step 5/6 - Installed package configuration"
    say "Configuring the installed gateway at $packaged_root through the jarvis CLI."
    if [ "$cloud_configured" = "1" ] && [ "$PROVIDER_KIND" = "custom" ]; then
      PROVIDER_URL="$PROVIDER_URL"
    fi
    if ! configure_packaged_primary "$packaged_root" "$jarvis" "$cloud_configured" "$key" "$model" "$overrides"; then
      die "Primary configuration did not finish."
    fi
    add_profile_line "export XCORE_OWNER_NAME=$(sq "$owner")"
    add_profile_line "export XCORE_ASSISTANT_NAME=$(sq "$assistant")"
    add_profile_line "export XCORE_TIMEZONE=$(sq "$tz")"
    add_profile_line "export XCORE_LANGUAGE=$(sq "$lang")"
    [ -n "$pin_hash" ] && add_profile_line "export XCORE_OWNER_PIN_SHA256=$pin_hash"
    write_profile "$profile_lines"
  fi

  # Optional supported automatic startup on Linux (systemd user service).
  if [ "$SOURCE_CHECKOUT" = "1" ] && [ "$(uname -s)" = "Linux" ] && command -v systemctl >/dev/null 2>&1 && { [ -d "$HOME/.config" ] || [ -w "$HOME" ]; }; then
    if yes_no "Install a systemd user service for automatic startup on this Linux host?" "n"; then
      unit_dir="$HOME/.config/systemd/user"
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
  elif [ "$SOURCE_CHECKOUT" = "0" ]; then
    say "Android startup uses the installed Magisk boot service (service.d). Check it after reboot."
  elif [ -f "${REPO}/boot.sh" ] || [ -x "${REPO}/scripts/cortex-android-install.sh" ]; then
    say "Android startup uses the installed Magisk boot service (service.d). Check it after reboot."
  fi

  say ""
  say "Step 7 - Verification"
  say "Configured, verified, unavailable and skipped results:"
  if [ "$SOURCE_CHECKOUT" = "1" ]; then
    load_env_optional() { set -a; [ -f "$DATA_DIR/env.sh" ] && . "$DATA_DIR/env.sh"; set +a; }
    load_env_optional || true
    if [ -x "$REPO/xcore.sh" ] || [ -f "$REPO/xcore.sh" ]; then
      bash "$REPO/xcore.sh" doctor || say "Doctor reported issues; review the output above."
    fi
    if [ "$cloud_configured" = "1" ]; then
      if [ "$test_authorized" = "1" ]; then
        say "Running authorized synthetic provider checks (conversation, JSON, tools, streaming)."
        bash "$REPO/xcore.sh" verify-cloud --authorize || say "Cloud verification reported an issue or could not run."
      else
        say "Running non-billable provider checks (authentication and model discovery). Live inference checks are skipped."
        bash "$REPO/xcore.sh" verify-cloud || say "Cloud verification reported an issue or could not run."
      fi
    else
      say "AI provider: skipped by owner. Offline deterministic mode remains available."
    fi
  else
    jarvis=$(find_jarvis) || die "The installed jarvis CLI was not found."
    if [ "$cloud_configured" = "1" ]; then
      if [ "$test_authorized" = "1" ]; then
        say "Running authorized synthetic provider checks (conversation, JSON, tools, streaming)."
        (cd "$PRIMARY_ROOT" && "$jarvis" verify-cloud --authorize) || say "Cloud verification reported an issue or could not run."
      else
        say "Running non-billable provider checks (authentication and model discovery). Live inference checks are skipped."
        (cd "$PRIMARY_ROOT" && "$jarvis" verify-cloud) || say "Cloud verification reported an issue or could not run."
      fi
    else
      say "AI provider: skipped by owner. Offline deterministic mode remains available."
    fi
  fi
  say ""
  say "Primary setup finished. Owner profile: $PROFILE"
  if [ "$SOURCE_CHECKOUT" = "1" ]; then
    say "Next: open the dashboard (xcore dashboard) or chat with: xcore"
  else
    say "Next: reboot or start the boot service, then use the dashboard or the installed gateway."
  fi
}

secondary_setup() {
  say ""
  hardware_report
  say ""
  say "X Cortex setup (Secondary). Cloud provider credentials are never requested on this device."
  if [ -n "$CORTEX_DIR" ]; then
    default_storage="$CORTEX_DIR"
  else
    default_storage="${CORTEX_PREFIX:-/data/adb/jarvis-cortex}"
  fi
  name=$(ask "Device name" "X Cortex")
  addr=$(getprop ro.product.model 2>/dev/null || hostname 2>/dev/null || echo "A10")
  device="$name ($addr)"
  primary=$(ask "Primary X Core private address (host:port for peer inference, for example 100.64.0.5:9844)" "")
  if [ -n "$primary" ]; then
    case "$primary" in
      *[!A-Za-z0-9._:-]*) die "Use host:port with letters, digits, dots, dashes or colons." ;;
    esac
  fi
  bind=$(ask "Cortex listen address on this device (private LAN or Tailscale, port 9844)" "0.0.0.0:9844")
  storage=$(ask "Storage directory" "$default_storage")
  identity=$(ask "Identity directory (node.der, key.der, peer.der)" "$storage/state")
  reserve=$(ask "Resource profile: RAM reserve in MB for the primary OS and Core" "350")
  heavy=$(ask "Maximum heavy agent concurrency (1 or 2)" "1")
  depth=$(ask "Knowledge graph expansion depth" "2")
  agent_mode=$(ask "Agent execution mode (cloud = peer inference through X Core, deterministic = local only)" "cloud")
  tick=$(ask "Workflow and proactive tick interval in seconds" "60")
  # Reject quotes and newlines so every value can be serialized as one safe
  # single-quoted shell assignment that the boot loader accepts.
  for value in "$device" "$bind" "$storage" "$identity"; do
    case "$value" in *"'"*) die "Configuration values must not contain single quotes." ;; esac
    case "$value" in *'
'*) die "Configuration values must not contain newlines." ;; esac
  done
  case "$bind" in ''|*[!A-Za-z0-9._:-]*) die "Listen address must use letters, digits, dots, dashes or colons." ;; esac
  case "$storage" in /*) ;; *) die "Storage directory must be an absolute path." ;; esac
  case "$storage" in *[!A-Za-z0-9._/@,+-]*) die "Storage directory contains unsupported characters." ;; esac
  case "$identity" in /*) ;; *) die "Identity directory must be an absolute path." ;; esac
  case "$identity" in *[!A-Za-z0-9._/@,+-]*) die "Identity directory contains unsupported characters." ;; esac
  case "$reserve" in ''|*[!0-9]*) die "Reserve must be a number." ;; esac
  case "$heavy" in 1|2) ;; *) die "Heavy concurrency must be 1 or 2." ;; esac
  case "$depth" in ''|*[!0-9]*) die "Graph depth must be a number." ;; esac
  case "$agent_mode" in cloud|deterministic) ;; *) die "Agent mode must be cloud or deterministic." ;; esac
  case "$tick" in ''|*[!0-9]*) die "Tick interval must be a number." ;; esac

  mkdir -p "$storage/state" "$identity"
  chmod 700 "$storage" "$storage/state" "$identity"
  # Generate the local mutual-TLS identity if none exists. Never overwrite.
  if command -v openssl >/dev/null 2>&1; then
    if [ ! -f "$identity/node.der" ] || [ ! -f "$identity/key.der" ]; then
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

  envfile="$storage/cortex.env"
  cat >"$envfile" <<ENV
# Project X Cortex (Device B) environment. Mode 600. No cloud credentials.
CORTEX_MODE=$(sq cortex)
CORTEX_DEVICE_NAME=$(sq "$device")
CORTEX_ADDR=$(sq "$bind")
CORTEX_DB=$(sq "$storage/state/cortex.db")
CORTEX_GRAPH=$(sq "$storage/state/graph.db")
CORTEX_MAIN=$(sq "$storage/state/main.db")
CORTEX_IDENTITY_DIR=$(sq "$identity")
CORTEX_RESERVE_MB=$(sq "$reserve")
CORTEX_HEAVY_CONCURRENCY=$(sq "$heavy")
CORTEX_GRAPH_DEPTH=$(sq "$depth")
CORTEX_AGENT_MODE=$(sq "$agent_mode")
CORTEX_TICK_SECONDS=$(sq "$tick")
ENV
  if [ -n "$primary" ]; then
    printf 'CORTEX_INFERENCE_PEER=%s\nCORTEX_INFERENCE_DIR=%s\n' "$(sq "$primary")" "$(sq "$identity")" >>"$envfile"
  fi
  chmod 600 "$envfile"
  say "Cortex environment written: $envfile"

  cortex_bin=""
  for candidate in "$SELF_DIR/cortexd" "$CORTEX_DIR/cortexd" "$REPO/cortexd" "$REPO/../cortexd" "$storage/cortexd"; do
    if [ -n "$candidate" ] && [ -x "$candidate" ]; then cortex_bin="$candidate"; break; fi
  done
  if [ -z "$cortex_bin" ] && command -v cortexd >/dev/null 2>&1; then cortex_bin=$(command -v cortexd); fi
  install_script=""
  for candidate in "$SELF_DIR/scripts/cortex-android-install.sh" "$CORTEX_DIR/scripts/cortex-android-install.sh" "$REPO/scripts/cortex-android-install.sh" "$storage/scripts/cortex-android-install.sh"; do
    if [ -n "$candidate" ] && [ -f "$candidate" ]; then install_script="$candidate"; break; fi
  done

  if [ -n "$CORTEX_DIR" ] && [ "$CORTEX_DIR" = "$storage" ] && [ -x "$storage/cortexd" ]; then
    say "Cortex is already installed in $storage. Keeping cortexd and the boot service."
  elif [ "$(id -u)" = "0" ] && [ -n "$cortex_bin" ] && [ -n "$install_script" ]; then
    if yes_no "Install cortexd and the boot service now as root?" "y"; then
      if CORTEX_PREFIX="$storage" CORTEX_ADDR="$bind" CORTEX_BIN="$cortex_bin" sh "$install_script" install; then
        # Keep the wizard-provided env values.
        if [ -f "$storage/cortex.env" ]; then
          grep -vE '^(CORTEX_DEVICE_NAME|CORTEX_IDENTITY_DIR|CORTEX_RESERVE_MB|CORTEX_HEAVY_CONCURRENCY|CORTEX_GRAPH_DEPTH|CORTEX_AGENT_MODE|CORTEX_TICK_SECONDS|CORTEX_INFERENCE_PEER|CORTEX_INFERENCE_DIR)=' "$storage/cortex.env" >"$storage/cortex.env.tmp" || true
          sed -n '/^CORTEX_DEVICE_NAME=/p;/^CORTEX_IDENTITY_DIR=/p;/^CORTEX_RESERVE_MB=/p;/^CORTEX_HEAVY_CONCURRENCY=/p;/^CORTEX_GRAPH_DEPTH=/p;/^CORTEX_AGENT_MODE=/p;/^CORTEX_TICK_SECONDS=/p;/^CORTEX_INFERENCE_PEER=/p;/^CORTEX_INFERENCE_DIR=/p' "$envfile" >>"$storage/cortex.env.tmp"
          chmod 600 "$storage/cortex.env.tmp"
          mv -f "$storage/cortex.env.tmp" "$storage/cortex.env"
        fi
      else
        say "Cortex install script reported an issue."
      fi
    fi
  else
    say "No rooted install performed. When ready, run: CORTEX_BIN=<path>/cortexd sh scripts/cortex-android-install.sh"
  fi

  say ""
  say "Connectivity and pairing check"
  if [ -n "$cortex_bin" ]; then
    if [ -f "$identity/peer.der" ] && [ -n "$primary" ]; then
      "$cortex_bin" nodes test "$primary" || say "Connectivity test failed. Check private network, port, peer.der and CORTEX_ADDR."
    else
      say "Connectivity test skipped: pair both devices first (peer.der and primary address are required)."
    fi
  else
    say "Connectivity test skipped: cortexd binary is not present."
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
