#!/usr/bin/env bash
# Host test for xcore.sh setup status reporting, using stubbed tools.
# Covers Google accounts, MCP servers, the second A10 node, cloud switch and
# the offline setup path.
set -euo pipefail

ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
SCRIPT="$ROOT/xcore.sh"
bash -n "$SCRIPT"

REAL_CURL=$(command -v curl)
REAL_PY=$(command -v python3)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

bin="$work/bin"
mkdir -p "$bin"
for t in whisper-cli ffmpeg espeak-ng npm; do
  printf '#!/usr/bin/env bash\nexit 0\n' >"$bin/$t"
  chmod +x "$bin/$t"
done
ln -s "$REAL_PY" "$bin/python3"

cat >"$bin/ip" <<'SH'
#!/usr/bin/env bash
if [ -f "${XCORE_HOME:-/nonexistent}/lan_missing" ]; then exit 0; fi
printf '2: eth0    inet 192.168.1.50/24 brd 192.168.1.255 scope global eth0\n'
SH
chmod +x "$bin/ip"

# Fake service endpoint checks; other curl calls use the host curl (embedder health).
cat >"$bin/curl" <<SH
#!/usr/bin/env bash
out=""; prev=""; stdin_data=""; has_k=0; has_dash=0
for a in "\$@"; do
  [ "\$prev" = "-o" ] && out="\$a"
  [ "\$a" = "-K" ] && has_k=1
  [ "\$a" = "-" ] && has_dash=1
  prev="\$a"
done
if [ "\$has_k" = 1 ] && [ "\$has_dash" = 1 ]; then stdin_data=\$(cat); fi
all="\$stdin_data \$*"
marker() { [ -f "\${XCORE_HOME:-/nonexistent}/\$1" ]; }
case "\$all" in
  *api.groq.com*)
    [ -n "\$out" ] && printf '{"data":[{"id":"llama-3.3-70b-versatile"}]}' > "\$out"
    printf '200'; exit 0 ;;
  *generativelanguage.googleapis.com*)
    [ -n "\$out" ] && printf '{"data":[{"id":"gemini-test"}]}' > "\$out"
    printf '200'; exit 0 ;;
  *api.telegram.org*)
    if marker telegram_fail; then
      [ -n "\$out" ] && printf '{"ok":false}' > "\$out"; printf '401'
    else
      [ -n "\$out" ] && printf '{"ok":true,"result":{"username":"testbot"}}' > "\$out"; printf '200'
    fi
    exit 0 ;;
  *"/auth/v1/settings"*)
    if marker supabase_fail; then printf '401'; else printf '200'; fi
    exit 0 ;;
  *"rpc/backup_owner"*)
    if marker backup_fail; then printf '401'
    else [ -n "\$out" ] && printf '"11111111-1111-1111-1111-111111111111"' > "\$out"; printf '200'; fi
    exit 0 ;;
  *192.168.1.50*)
    if marker lan_fail; then printf '000'; else printf '401'; fi
    exit 0 ;;
  *"127.0.0.1:"*"/v1/status"*)
    if marker dash_token_fail; then printf '401'; else printf '200'; fi
    exit 0 ;;
esac
exec "$REAL_CURL" "\$@"
SH
chmod +x "$bin/curl"

printf 'gguf' >"$work/embed.gguf"
printf 'whisper' >"$work/whisper.bin"
printf '%s' '{"calendar":{"enabled":true,"url":"https://calendar.example/mcp","probe":"https://connectivity.example/health","tools":{"lookup":{"risk":"read"}}}}' >"$work/mcp-valid.json"
printf '%s' '{"calendar":{"enabled":true}}' >"$work/mcp-invalid.json"

cat >"$bin/llama-server" <<'PY'
#!/usr/bin/python3
import http.server, os, socketserver
port = int(os.environ.get("TEST_EMBED_PORT", "18282"))
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200); self.end_headers(); self.wfile.write(b'{}')
    def log_message(self, *a): pass
socketserver.TCPServer.allow_reuse_address = True
with socketserver.TCPServer(('127.0.0.1', port), H) as s:
    s.serve_forever()
PY
chmod +x "$bin/llama-server"

make_stub() {
  cat >"$1/jarvis" <<'SH'
#!/usr/bin/env bash
cd "$PWD" || exit 1
cmd="${1:-}"
case "$cmd" in
  status)
    if [ -f server.pid ] && kill -0 "$(cat server.pid 2>/dev/null)" 2>/dev/null; then
      printf '{"status":"ready","models":"offline","zone":"UTC"}\n'
    else exit 1; fi ;;
  serve) echo $$ > server.pid; trap 'rm -f server.pid; exit 0' TERM INT; while true; do sleep 1; done ;;
  chat) printf '{"id":1,"reply":"168","task":1}\n' ;;
  tasks) printf '{"items":[{"id":1,"status":"done","kind":"chat","title":"test"}]}\n' ;;
  reminders) printf '{"items":["1 water"]}\n' ;;
  doctor) printf '{"status":"ready","android_probes":{"root":true}}\n' ;;
  voice)
    if [ -f voice_fail ]; then printf '{"button":{"configured":false}}\n'; else printf '{"button":{"configured":true}}\n'; fi ;;
  cloud) [ -f cloud_fail ] && exit 1; printf '{"ok":true}\n' ;;
  brief) [ "${2:-}" = "resume" ] && touch brief.on; printf '{"paused":false}\n' ;;
  embedding)
    if [ "${2:-}" = "set" ]; then touch embedding.on; printf '{"enabled":true,"provider":"local","model":"bge-small-en-v1.5"}\n';
    else [ -f embedding.on ] && printf '{"enabled":true}\n' || printf '{"enabled":false}\n'; fi ;;
  indexing)
    if [ "${2:-}" = "list" ]; then [ -f embedding.on ] && printf '{"items":[{"active":true}]}\n' || printf '{"items":[]}\n';
    else printf '{"ok":true}\n'; fi ;;
  google)
    if [ -f google_active ]; then printf '{"items":[{"id":1,"email":"owner@example.com","scopes":"calendar","revoked":false,"updated_at":1,"has_refresh":true}]}\n'
    elif [ -f google_revoked ]; then printf '{"items":[{"id":1,"email":"owner@example.com","scopes":"calendar","revoked":true,"updated_at":1,"has_refresh":true}]}\n'
    elif [ -f google_no_refresh ]; then printf '{"items":[{"id":1,"email":"owner@example.com","scopes":"calendar","revoked":false,"updated_at":1,"has_refresh":false}]}\n'
    else printf '{"items":[]}\n'; fi ;;
  mcp)
    if [ -f mcp_ok ]; then printf '{"tools":["lookup"]}\n';
    elif [ -f mcp_error ]; then printf '{"error":"Offline. Remote MCP unavailable."}\n';
    else printf '{"error":"MCP server unavailable"}\n'; exit 1; fi ;;
  nodes) [ -f node_paired ] && printf '{"items":["a10-node-2"]}\n' || printf '{"items":[]}\n' ;;
  token) printf '{"token":"test-dashboard-token"}\n' ;;
  *) printf '{"ok":true}\n' ;;
esac
SH
  chmod +x "$1/jarvis"
}

# setup_scenario NAME PORT MODE [marker...]
# MODE is online, offline or invalidmcp. Markers are files read by the stub.
setup_scenario() {
  local name=$1 port=$2 mode=$3
  shift 3
  local repo="$work/repo-$name" home="$work/home-$name" data="$work/data-$name"
  rm -rf "$repo" "$home" "$data"
  mkdir -p "$repo" "$home" "$data"
  cp "$SCRIPT" "$repo/xcore.sh"; chmod +x "$repo/xcore.sh"
  make_stub "$repo"
  local marker
  for marker in "$@"; do touch "$data/$marker"; done
  local -a extra=()
  if [ "$mode" != offline ]; then
    extra+=(XCORE_GROQ_KEY="gsk_test_key" XCORE_BOT_TOKEN="123456:ABCdef"
      XCORE_SUPABASE_URL="http://127.0.0.1:54321" XCORE_SUPABASE_ANON_KEY="anon.key"
      XCORE_OWNER_ID="11111111-1111-1111-1111-111111111111"
      XCORE_SETUP_SUPABASE_TOKEN="synthetictoken"
      XCORE_SETUP_DEVICE_ID="22222222-2222-2222-2222-222222222222"
      XCORE_SETUP_RECOVERY="synthetic-recovery" XCORE_SETUP_MAIL_KEY="synthetic-mail"
      XCORE_SETUP_EMBED_MODEL="$work/embed.gguf" XCORE_SETUP_EMBED_PORT="$port"
      XCORE_SETUP_WHISPER_MODEL="$work/whisper.bin"
      XCORE_SETUP_JARVIS_INPUT="/dev/null" XCORE_SETUP_JARVIS_MIC="tinycap"
      XCORE_SETUP_GOOGLE_CLIENT_ID="abc.apps.googleusercontent.com"
      XCORE_SETUP_LAN="192.168.1.50")
    if [ -n "${TEST_CLOUD_KIND:-}" ]; then
      extra+=(XCORE_CLOUD_KIND="$TEST_CLOUD_KIND" XCORE_CLOUD_KEY="gsk_test_key")
    fi
    if [ -n "${TEST_CLOUD_MODEL:-}" ]; then
      extra+=(XCORE_CLOUD_MODEL="$TEST_CLOUD_MODEL")
    fi
  fi
  if [ "$mode" = invalidmcp ]; then
    extra+=(XCORE_SETUP_MCP_CONFIG="$work/mcp-invalid.json")
  else
    extra+=(XCORE_SETUP_MCP_CONFIG="$work/mcp-valid.json")
  fi
  local rc=0
  env -i "${extra[@]}" HOME="$home" XCORE_HOME="$data" PATH="$bin:/usr/bin:/bin" \
    LLAMA_SERVER="$bin/llama-server" TEST_EMBED_PORT="$port" XCORE_DASHBOARD_START=0 \
    bash -c 'cd "$1" && bash ./xcore.sh setup </dev/null > "$2/out.log" 2>&1' _ "$repo" "$data" || rc=$?
  ( cd "$repo" && env HOME="$home" XCORE_HOME="$data" PATH="$bin:/usr/bin:/bin" bash ./xcore.sh stop </dev/null >/dev/null 2>&1 ) || true
  SCENARIO_RC=$rc
  SCENARIO_DATA=$data
  SCENARIO_REPO=$repo
}

# 1. Full setup with real positive answers.
setup_scenario pos 18282 online google_active mcp_ok node_paired
grep -E 'Cloud: on|Google accounts|MCP tools|MCP config|Second A10|Required service|All required|Not set up yet|Self-test' "$SCENARIO_DATA/out.log" || true
test "$SCENARIO_RC" = 0
grep -q 'Cloud: on with Groq' "$SCENARIO_DATA/out.log"
grep -q 'Google accounts: connected.' "$SCENARIO_DATA/out.log"
grep -q 'MCP tools: on (1 server(s) answered).' "$SCENARIO_DATA/out.log"
grep -q 'Second A10 compute node: paired (a10-node-2).' "$SCENARIO_DATA/out.log"
grep -q 'All required services are set up.' "$SCENARIO_DATA/out.log"
grep -q 'Telegram: bot token verified with the Telegram API.' "$SCENARIO_DATA/out.log"
grep -q 'Dashboard: Supabase project and gateway token verified.' "$SCENARIO_DATA/out.log"
grep -q 'Supabase backup and sync: access token and backup schema verified with Supabase.' "$SCENARIO_DATA/out.log"
grep -q 'Encrypted relay: mail key saved and Supabase verified.' "$SCENARIO_DATA/out.log"
grep -q 'LAN HTTP: gateway answers on http://192.168.1.50' "$SCENARIO_DATA/out.log"
grep -q 'Voice: Whisper model, tools and gateway voice status verified.' "$SCENARIO_DATA/out.log"
test -f "$SCENARIO_DATA/mcp.json"

# 2. Revoked Google account, MCP error, no node, cloud switch fails.
setup_scenario neg 18283 online google_revoked mcp_error cloud_fail
grep -E 'Cloud:|Google accounts|Google OAuth client saved|MCP tools|MCP server|Second A10|Required service|Not set up yet|All required|Self-test' "$SCENARIO_DATA/out.log" || true
test "$SCENARIO_RC" = 0
grep -q 'cloud switch did not turn on (required).' "$SCENARIO_DATA/out.log"
grep -q 'no active Google account with refresh access is connected (required).' "$SCENARIO_DATA/out.log"
grep -q 'MCP server(s) did not answer: calendar (required).' "$SCENARIO_DATA/out.log"
grep -q 'Second A10 compute node not set up (required).' "$SCENARIO_DATA/out.log"
grep -q 'Not set up yet: cloud google oauth mcp tools second A10 compute node' "$SCENARIO_DATA/out.log"
! grep -q 'Google accounts: connected.' "$SCENARIO_DATA/out.log"
! grep -q 'MCP tools: on' "$SCENARIO_DATA/out.log"

# 3. MCP config has no usable server.
setup_scenario mcp 18284 invalidmcp google_active node_paired
test "$SCENARIO_RC" = 0
grep -q 'MCP config has no usable enabled servers (required).' "$SCENARIO_DATA/out.log"
grep -q 'Not set up yet: mcp tools' "$SCENARIO_DATA/out.log"
! grep -q 'MCP tools: on' "$SCENARIO_DATA/out.log"

# 4. Empty offline setup still exits 0 and lists missing required services.
setup_scenario off 18285 offline
grep -E 'Google accounts|MCP tools|Second A10|Required service|Not set up yet|Laptop tools|Self-test' "$SCENARIO_DATA/out.log" || true
test "$SCENARIO_RC" = 0
grep -q 'Self-test passed: X answered 168.' "$SCENARIO_DATA/out.log"
status_line=$(grep 'Not set up yet:' "$SCENARIO_DATA/out.log")
for item in "cloud" "telegram" "dashboard" "supabase backup and sync" "encrypted relay" "mcp tools" "google oauth" "lan http" "second A10 compute node"; do
  case "$status_line" in
    *"$item"*) ;;
    *) echo "missing expected item: $item"; exit 1 ;;
  esac
done
# Voice and embedding model files must not be mandatory in normal setup.
for item in "voice" "embeddings"; do
  case "$status_line" in
    *"$item"*) echo "optional model item should not be required: $item"; exit 1 ;;
  esac
done
case "$status_line" in
  *"laptop tools"*) echo "laptop tools should not be missing"; exit 1 ;;
esac
! grep -q 'Google accounts: connected.' "$SCENARIO_DATA/out.log"
! grep -q 'MCP tools: on' "$SCENARIO_DATA/out.log"

# 4b. Gemini profile: provider kind selects the Google OpenAI-compatible endpoint.
TEST_CLOUD_KIND=gemini TEST_CLOUD_MODEL=gemini-test setup_scenario gemini 18287 online google_active mcp_ok node_paired
test "$SCENARIO_RC" = 0
grep -q 'Cloud: on with Gemini' "$SCENARIO_DATA/out.log"
grep -q 'JARVIS_CLOUD_PROFILE=google' "$SCENARIO_DATA/env.sh"
grep -q 'JARVIS_CLOUD_MODEL=gemini-test' "$SCENARIO_DATA/env.sh"

# 5. Live checks fail: Telegram, Supabase, backup, LAN and voice are reported missing.
setup_scenario live 18286 online google_active mcp_ok node_paired telegram_fail supabase_fail backup_fail lan_fail voice_fail
test "$SCENARIO_RC" = 0
status_line=$(grep 'Not set up yet:' "$SCENARIO_DATA/out.log")
for item in "telegram" "dashboard" "supabase backup and sync" "encrypted relay" "lan http"; do
  case "$status_line" in
    *"$item"*) ;;
    *) echo "missing expected live-fail item: $item"; exit 1 ;;
  esac
done
! grep -q 'Telegram: bot token verified' "$SCENARIO_DATA/out.log"
! grep -q 'Dashboard: Supabase project and gateway token verified.' "$SCENARIO_DATA/out.log"
! grep -q 'Supabase backup and sync: access token' "$SCENARIO_DATA/out.log"
! grep -q 'LAN HTTP: gateway answers' "$SCENARIO_DATA/out.log"
! grep -q 'Voice: Whisper model' "$SCENARIO_DATA/out.log"

# 6. Chat commands print readable text, not raw JSON.
chat_out=$(cd "$SCENARIO_REPO" && printf '/status\n/tasks\n/reminders\n/doctor\n/exit\n' | \
  env -i HOME="$work/home-pos" XCORE_HOME="$SCENARIO_DATA" PATH="$bin:/usr/bin:/bin" \
  LLAMA_SERVER="$bin/llama-server" TEST_EMBED_PORT=18282 JARVIS_PORT=18290 \
  bash ./xcore.sh chat 2>&1) || true
( cd "$SCENARIO_REPO" && env HOME="$work/home-pos" XCORE_HOME="$SCENARIO_DATA" PATH="$bin:/usr/bin:/bin" JARVIS_PORT=18290 bash ./xcore.sh stop </dev/null >/dev/null 2>&1 ) || true
printf '%s' "$chat_out" | grep -q 'status: ready'
printf '%s' "$chat_out" | grep -q 'models: offline'
printf '%s' "$chat_out" | grep -q -- '- 1 water'
printf '%s' "$chat_out" | grep -q 'id: 1, status: done'
printf '%s' "$chat_out" | grep -q 'root: yes'
! printf '%s' "$chat_out" | grep -q '{"status"'
! printf '%s' "$chat_out" | grep -q '{"items"'

# 7. Non-interactive chat formats the reply wrapper.
chat_reply=$(cd "$SCENARIO_REPO" && env -i HOME="$work/home-pos" XCORE_HOME="$SCENARIO_DATA" PATH="$bin:/usr/bin:/bin" \
  LLAMA_SERVER="$bin/llama-server" TEST_EMBED_PORT=18282 JARVIS_PORT=18290 \
  bash ./xcore.sh chat "calculate 24 * 7" 2>&1) || true
( cd "$SCENARIO_REPO" && env HOME="$work/home-pos" XCORE_HOME="$SCENARIO_DATA" PATH="$bin:/usr/bin:/bin" JARVIS_PORT=18290 bash ./xcore.sh stop </dev/null >/dev/null 2>&1 ) || true
test "$chat_reply" = "168"

echo "xcore setup tests passed"
