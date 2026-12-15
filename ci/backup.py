"""Local Supabase only. No service-role credentials."""
import json, os, secrets, sqlite3, subprocess, tempfile, urllib.request, uuid
from urllib.error import HTTPError

url = "http://127.0.0.1:54321"
anon = os.environ["ANON_KEY"]
device = str(uuid.uuid4())
def request(path, token=anon, body=None):
    req = urllib.request.Request(url + path, None if body is None else json.dumps(body).encode(),
        {"apikey": anon, "Authorization": "Bearer " + token, "Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=10) as response:
        return json.loads(response.read() or "null")

def signup():
    return request("/auth/v1/signup", body={"email": str(uuid.uuid4())+"@example.org",
        "password": secrets.token_hex(24)})["access_token"]

a, b = signup(), signup()
env = dict(os.environ, SUPABASE_URL=url, SUPABASE_ANON_KEY=anon, SUPABASE_TOKEN=a,
           JARVIS_DEVICE=device, JARVIS_RECOVERY=secrets.token_hex(32), JARVIS_MAIL_KEY=secrets.token_hex(32))
def run(*args):
    subprocess.run(["target/debug/jarvis", *args], env=env, check=True, timeout=120)

run("selftest","restore")
for table in ("devices","oplog_remote","snapshots","commands","heartbeats","web_search"):
    path = "/rest/v1/"+table
    if table in ("commands","heartbeats","web_search"):
        payload = {"commands":{"args":{"cmd_enc":"AA=="},"sig":""},"heartbeats":{},
                   "web_search":{"body":"test","source":"chunks","pk":1}}[table]
        request(path,a,dict(payload,device_id=device))
    rows = request(path,a)
    assert rows and request(path,b)==[]
    row = rows[0]
    row.pop("revision",None)
    try:
        request(path,b,row)
    except HTTPError as err:
        assert err.code == 403
    else:
        raise AssertionError(table)
snapshot = request("/rest/v1/snapshots",a)[0]
object_path = "/storage/v1/object/jarvis/"+snapshot["user_id"]+"/"+device+"/"+snapshot["blob_path"]
for body in (None,{"bad":True}):
    try:
        request(object_path,b,body)
    except HTTPError as err:
        assert err.code in (400,403,404)
    else:
        raise AssertionError("private bucket")
with tempfile.TemporaryDirectory() as folder:
    db = folder+"/phone.db"
    env["JARVIS_DB"]=db; run("restore","--from","supabase")
    with sqlite3.connect(db) as c:
        c.execute("insert into chunks(text,sha256) values('blue notebook','test')")
        c.executemany("insert into messages(ts,channel,role,text) values(3,'api','user',?)",
                      [(str(i),) for i in range(130)])
    c.close()
    run("mail",str(uuid.uuid4()),"status")
    run("sync",db)
    assert not request("/rest/v1/web_search",a)
    assert len(request("/rest/v1/oplog_remote",a)) == 133
    assert not request("/rest/v1/commands?state=eq.pending",a)
    os.unlink(db)
    env["JARVIS_DB"]=db; run("restore","--from","supabase")
    with sqlite3.connect(db) as c:
        assert c.execute("select count(*) from messages").fetchone()==(131,)
        assert c.execute("select count(*) from chunks_fts where chunks_fts match 'blue'").fetchone()==(1,)
    if os.path.exists("web/node_modules"):
        subprocess.run(["node","web/check.mjs"],env=env,check=True,timeout=60)
    env["JARVIS_CONFIG"]=folder+"/config.toml"
    with open(env["JARVIS_CONFIG"],"w") as config:
        config.write("[sync]\nencrypt=false\nplaintext_tables=['chunks']")
    run("sync",db)
    assert request("/rest/v1/web_search",a)[0]["body"]=="blue notebook"
print("Backup, recovery, mailbox and two-user RLS passed")
