#!/usr/bin/env python3
"""Protocol test for the Linux worker daemon.

Two real daemon processes simulate a laptop and an Oracle host. A local HTTP
fixture implements the gateway worker protocol, expires the first lease and
reassigns the same stable task with a newer fence. The stale worker must not be
able to complete the task. No gateway credential or live service is used.
"""
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = pathlib.Path(__file__).resolve().parent


class State:
    def __init__(self):
        self.lock = threading.Lock()
        self.workers = {}
        self.tasks = {}
        self.leases = {}
        self.attempts = 0
        self.first = None
        self.second_leased = False
        self.completed = []


class Handler(BaseHTTPRequestHandler):
    state = None

    def log_message(self, *args):
        pass

    def reply(self, code, body):
        raw = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def do_POST(self):
        length = int(self.headers.get("content-length", "0"))
        if length > 65536:
            return self.reply(413, {"error": "large"})
        body = json.loads(self.rfile.read(length) or b"{}")
        if self.headers.get("authorization") != "Bearer test-token":
            return self.reply(401, {"error": "denied"})
        path = self.path
        s = self.state
        with s.lock:
            if path == "/v1/workers/register":
                name = body.get("name")
                s.workers.setdefault(name, len(s.workers) + 1)
                return self.reply(200, {"id": s.workers[name], "ok": True})
            if path == "/v1/workers/heartbeat":
                return self.reply(200, {"ok": True})
            if path == "/v1/workers/lease":
                name = body.get("name")
                now = time.time()
                for task_id, task in s.tasks.items():
                    if task["status"] not in ("queued", "running"):
                        continue
                    lease = s.leases.get(task_id)
                    if lease and lease["expires"] > now:
                        # Simulate a lost heartbeat: a different worker may take
                        # over the same stable task with a newer fence.
                        if lease["worker"] == name or s.second_leased:
                            continue
                    if lease:
                        s.leases.pop(task_id, None)
                    s.attempts += 1
                    fence = s.attempts
                    if s.first is None:
                        s.first = name
                    else:
                        s.second_leased = True
                    s.leases[task_id] = {
                        "worker": name,
                        "attempt": "attempt-%d" % fence,
                        "fence": fence,
                        "expires": now + 60,
                    }
                    task["status"] = "running"
                    return self.reply(200, {
                        "task": task,
                        "attempt_id": "attempt-%d" % fence,
                        "fence": fence,
                        "expires_at": int(now + 60),
                    })
                return self.reply(200, {"task": None})
            if path == "/v1/workers/renew":
                task_id = body.get("task_id")
                lease = s.leases.get(task_id)
                if not lease or lease["worker"] != body.get("name"):
                    return self.reply(409, {"error": "lost"})
                lease["expires"] = time.time() + 60
                return self.reply(200, {
                    "attempt_id": lease["attempt"], "fence": lease["fence"],
                    "expires_at": int(lease["expires"]),
                })
            if path == "/v1/workers/progress":
                return self.reply(200, {"ok": True})
            if path == "/v1/workers/cancel":
                return self.reply(200, {"cancel": False})
            if path == "/v1/workers/complete":
                task_id = body.get("task_id")
                lease = s.leases.get(task_id)
                if not lease or lease["worker"] != body.get("name") or lease["fence"] != body.get("fence"):
                    return self.reply(409, {"error": "stale"})
                if body.get("name") == s.first and not s.second_leased:
                    return self.reply(409, {"error": "hold for failover"})
                s.tasks[task_id]["status"] = body.get("status")
                s.tasks[task_id]["result"] = body.get("result")
                s.completed.append(body.get("name"))
                s.leases.pop(task_id, None)
                return self.reply(200, {"ok": True})
        return self.reply(404, {"error": "missing"})


def make_repo(root):
    repo = root / "repo"
    repo.mkdir()
    (repo / "note.txt").write_text("hello\n", encoding="utf-8")
    env = dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.com",
               GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@example.com")
    subprocess.run(["git", "init", "-q"], cwd=repo, check=True, env=env)
    subprocess.run(["git", "add", "."], cwd=repo, check=True, env=env)
    subprocess.run(["git", "commit", "-qm", "base"], cwd=repo, check=True, env=env)
    return repo


class DaemonTest(unittest.TestCase):
    def test_two_workers_failover_with_fencing(self):
        state = State()
        Handler.state = state
        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        root = pathlib.Path(tempfile.mkdtemp(prefix="projectx-daemon-test-"))
        repo = make_repo(root)
        token = root / "token"
        token.write_text("test-token", encoding="utf-8")
        os.chmod(token, 0o600)
        job = {"repo": str(repo), "task": "noop", "network": True, "tests": []}
        state.tasks[1] = {
            "id": 1, "kind": "coding", "status": "queued",
            "payload": json.dumps({"job": job}),
        }
        base = "http://127.0.0.1:%d" % server.server_address[1]
        procs = []
        for name in ("laptop", "oracle"):
            procs.append(subprocess.Popen(
                [sys.executable, str(ROOT / "daemon.py"), "--gateway", base,
                 "--name", name, "--token-file", str(token), "--once",
                 "--lease-seconds", "30", "--heartbeat", "5"],
                stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            ))
        errors = []
        for proc in procs:
            _, err = proc.communicate(timeout=90)
            errors.append(err.decode("utf-8", "replace"))
        server.shutdown()
        if state.tasks[1]["status"] != "done":
            print("daemon stderr:", errors, file=sys.stderr)
        self.assertEqual(state.tasks[1]["status"], "done")
        self.assertGreaterEqual(state.attempts, 2)
        self.assertEqual(len(state.completed), 1)
        self.assertIn(state.completed[0], ("laptop", "oracle"))


if __name__ == "__main__":
    unittest.main()
