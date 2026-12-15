#!/usr/bin/env bash
set -euo pipefail
umask 077
root=$(mktemp -d)
a=j11a-$$
b=j11b-$$
cleanup() {
 docker rm -f "$a" "$b" >/dev/null 2>&1 || true
 docker network rm "$a" >/dev/null 2>&1 || true
 rm -rf "$root"
}
trap cleanup EXIT
docker network create --internal "$a" >/dev/null
identity() {
 openssl req -x509 -newkey ed25519 -nodes -subj /CN=jarvis.local -addext subjectAltName=DNS:jarvis.local -addext basicConstraints=critical,CA:FALSE -keyout "$1/key.pem" -outform DER -out "$1/node.der" 2>/dev/null
 openssl pkcs8 -topk8 -nocrypt -in "$1/key.pem" -outform DER -out "$1/key.der"
}
for node in "$a" "$b"; do
 dir="$root/$node"
 mkdir "$dir"
 identity "$dir"
 cat >"$dir/services.toml" <<'TOML'
[embed]
command="/usr/local/bin/python"
args=["model.py"]
port=8123
probe="/health"
rss_mb=10
warm_s=30
offload=true
TOML
 cat >"$dir/model.py" <<'PY'
from http.server import BaseHTTPRequestHandler, HTTPServer
import time,os
class Model(BaseHTTPRequestHandler):
 def do_GET(self):
  self.send_response(200)
  self.end_headers()
 def do_POST(self):
  if os.getenv("NODE")=="B" and self.rfile.read(int(self.headers["Content-Length"]))==b"X":
   open("started","w").close()
   time.sleep(15)
  self.send_response(200)
  self.send_header("Content-Length","1")
  self.end_headers()
  self.wfile.write(os.environ["NODE"].encode())
HTTPServer(("127.0.0.1",8123),Model).serve_forever()
PY
done
cp "$root/$a/node.der" "$root/$b/pending.der"
cp "$root/$b/node.der" "$root/$a/pending.der"
openssl rand 32 >"$root/$a/jarvis-pair.code"
cp "$root/$a/jarvis-pair.code" "$root/$b/jarvis-pair.code"
mkdir -p "$root/power/battery"
echo 80 >"$root/power/battery/capacity"
echo 340 >"$root/power/battery/temp"
start() {
 docker run -d --name "$1" --network "$a" --memory "$2" --user "$(id -u):$(id -g)" -e NODE="$3" -v "$root/$1:/node" -w /node -v "$PWD/target/debug/jarvisd:/bin/jarvisd:ro" -v "$PWD/target/debug/jarvis:/bin/jarvis:ro" "${@:4}" python:3.13-slim sleep 180 >/dev/null
}
start "$a" 256m A
start "$b" 512m B -v "$root/power:/sys/class/power_supply:ro"
addr=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$b"):9843
call() { docker exec -i "$a" jarvisd cluster "$1" "$addr"; }
reject() { if "$@" >/dev/null 2>&1; then echo "unexpected acceptance" >&2;exit 1;fi; }
docker exec -d "$b" jarvisd cluster extension 0.0.0.0:9843
sleep 0.3
cd "$root/$a"
cp pending.der peer.der
reject call health
rm peer.der
cp jarvis-pair.code replay
call pair
cp replay jarvis-pair.code
cp peer.der pending.der
reject call pair
call health
cp node.der valid
cp key.der key
cp key.pem orig.pem
identity .
reject call health
cp valid node.der
cp key key.der
openssl x509 -inform DER -in valid -signkey orig.pem -not_before 200101000000Z -not_after 210101000000Z -outform DER -out node.der
cp node.der "../$b/peer.der"
reject call health
cp valid node.der
cp valid "../$b/peer.der"
call health >/dev/null
job='{"role":"embed","policy":"public","data":[65]}'
echo "$job" | call primary | grep -Fx '[66]'
echo "${job/public/sensitive}" | call primary | grep -Fx '[65]'
echo "${job/65/88}" | call primary >result &
pid=$!
for _ in {1..100};do [[ ! -f ../$b/started ]] || break;sleep 0.1;done
test -f "../$b/started"
docker kill "$b" >/dev/null
wait "$pid"
grep -Fx '[65]' result
docker exec "$a" jarvis nodes remove
test ! -e peer.der
echo 'cluster passed'
