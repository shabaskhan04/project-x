"""Linux host only. Run inside a disposable private working directory."""
import http.client
import json
import os
from pathlib import Path
import random
import resource
import socket
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import time

root = Path.cwd()
if sys.argv[1:] not in ([], ["--smoke"], ["--quick"]):
    sys.exit("usage: soak.py [--smoke | --quick]")
smoke = sys.argv[1:] == ["--smoke"]
count, duration = (100, 10) if smoke else (10000, 0 if "--quick" in sys.argv else 86400)
rng = random.Random(16)
lib = root / "target/chaos.so"
subprocess.run(["cc", "-Wall", "-Werror", "-shared", "-fPIC", "ci/chaos.c", "-ldl",
                "-o", lib], check=True)
env = dict(PATH=os.defpath, MALLOC_ARENA_MAX="2", LD_PRELOAD=str(lib), JARVIS_PORT="0")
children = {}


def start(name):
    args = ["serve"] if name == "jarvis" else ["services.toml", "heartbeat"]
    with open("events.log", "ab") as log:
        child = subprocess.Popen([root / "target/release" / name, *args], env=env,
                                 stdout=log, stderr=log, stdin=subprocess.DEVNULL)
    children[name] = child
    for _ in range(200):
        assert child.poll() is None, (name, child.returncode, sorted(p.name for p in Path(".").iterdir()))
        if name == "jarvisd":
            if Path("heartbeat").exists():
                return
        else:
            try:
                request("/v1/status")
                return
            except OSError:
                pass
        time.sleep(.025)
    raise RuntimeError("startup timeout")


def request(path, **body):
    conn = http.client.HTTPConnection("localhost")
    with socket.socket(socket.AF_UNIX) as sock:
        sock.settimeout(5)
        sock.connect("jarvis.sock")
        conn.sock = sock
        conn.request("POST" if body else "GET", path, json.dumps(body) if body else None,
                     {"Content-Type": "application/json"})
        response = conn.getresponse()
        assert response.status == 200, (path, response.status)
        assert len(response.read(65537)) <= 65536


def run():
    Path("services.toml").touch()
    start("jarvisd")
    start("jarvis")
    begin = time.monotonic()
    rss = {name: [] for name in children}
    expected = {"chunks": [], "reminders": []}
    for i in range(count):
        if rng.randrange(20) == 0:
            name = rng.choice(list(children))
            children[name].kill()
            children[name].wait(5)
            if name == "jarvisd":
                Path("heartbeat").unlink(missing_ok=True)
            start(name)
        for fault in ("jump", "pressure", "offline"):
            if rng.randrange(10) == 0:
                Path(fault).write_text("MemAvailable: 10000 kB\n")
            else:
                Path(fault).unlink(missing_ok=True)
        text = f"sample {i}"
        if i % 10 == 0:
            request("/v1/reminders", text=text, when="in 10 minutes")
            expected["reminders"].append(text)
        elif i % 2:
            request("/v1/memory/add", text=text)
            expected["chunks"].append(text)
        else:
            request("/v1/chat", text=text)
        for name, child in children.items():
            assert child.poll() is None
            pages = Path(f"/proc/{child.pid}/statm").read_text().split()[1]
            rss[name].append(int(pages) * os.sysconf("SC_PAGE_SIZE"))
        assert Path("events.log").stat().st_size < 1048576
        time.sleep(max(0, begin + duration * (i + 1) / count - time.monotonic()))
    with sqlite3.connect("jarvis.db") as db:
        assert db.execute("pragma integrity_check").fetchone() == ("ok",)
        for table, values in expected.items():
            assert [r[0] for r in db.execute(f"select text from {table} order by id")] == values
    for name, samples in rss.items():
        series = samples[count // 5:]
        growth = statistics.linear_regression(range(len(series)), series).slope * len(series)
        print(name, "peak bytes", max(samples), "fitted growth", round(growth))
        if name == "jarvisd":
            assert max(samples) <= 25000000
        if not smoke:
            assert growth <= 1048576


with tempfile.TemporaryDirectory(dir="target") as temp:
    os.chdir(temp)
    resource.setrlimit(resource.RLIMIT_AS, (400000000, 400000000))
    try:
        run()
    finally:
        for process in children.values():
            process.kill()
            process.wait(5)
        os.chdir(root)
