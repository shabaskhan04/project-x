#!/usr/bin/env python3
"""Project-X Linux worker daemon.

Registers with the gateway, polls for approved coding jobs, renews its lease,
reports progress, honours cancellation, runs the isolated worker in a child
process and returns a patch plus a test report. It never pushes, deploys or
reads gateway credentials. The bearer token is read from the environment or a
private 0600 file, never from argv.

Example:
  JARVIS_WORKER_TOKEN=... python3 tools/worker/daemon.py \
      --gateway http://127.0.0.1:8765 --name laptop --once
"""
import argparse
import json
import os
import pathlib
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

MAX_BODY = 1024 * 1024
NAME = re.compile(r"^[A-Za-z0-9@._-]{1,64}$")


class DaemonError(Exception):
    pass


def token_from(args):
    if args.token_file:
        path = pathlib.Path(args.token_file)
        meta = path.stat()
        if not path.is_file() or meta.st_mode & 0o077:
            raise DaemonError("token file must be a private 0600 regular file")
        value = path.read_text(encoding="utf-8").strip()
    else:
        value = os.environ.get("JARVIS_WORKER_TOKEN", "").strip()
    if not value or len(value) > 4096 or any(ord(c) < 32 for c in value):
        raise DaemonError("worker token is missing or invalid")
    return value


def gateway_url(value):
    if not value or len(value) > 512:
        raise DaemonError("gateway URL is invalid")
    if value.startswith("https://"):
        return value.rstrip("/")
    if value.startswith("http://127.0.0.1:") or value.startswith("http://[::1]:"):
        return value.rstrip("/")
    raise DaemonError("gateway must be HTTPS or loopback HTTP")


class Api:
    def __init__(self, base, token):
        self.base = base
        self.token = token

    def call(self, path, body):
        data = json.dumps(body).encode("utf-8")
        request = urllib.request.Request(
            self.base + path,
            data=data,
            method="POST",
            headers={
                "Authorization": "Bearer " + self.token,
                "Content-Type": "application/json",
                "Accept": "application/json",
            },
        )
        try:
            with urllib.request.urlopen(request, timeout=20) as response:
                raw = response.read(MAX_BODY)
        except urllib.error.HTTPError as exc:
            raise DaemonError("gateway returned %d" % exc.code) from None
        except (urllib.error.URLError, TimeoutError, OSError):
            raise DaemonError("gateway unreachable") from None
        if not raw:
            return {}
        try:
            return json.loads(raw.decode("utf-8"))
        except ValueError:
            raise DaemonError("gateway returned invalid JSON") from None


def child_env(home, tmp):
    return {
        "PATH": "/usr/local/bin:/usr/bin:/bin",
        "HOME": str(home),
        "TMPDIR": str(tmp),
        "LANG": "C",
        "LC_ALL": "C",
    }


def run_one(api, name, task, attempt, fence, lease_seconds, heartbeat, limits):
    task_id = task["id"]
    payload = task.get("payload")
    try:
        job = json.loads(payload)["job"] if payload else None
    except (TypeError, ValueError, KeyError):
        job = None
    if not isinstance(job, dict):
        api.call("/v1/workers/complete", {
            "name": name, "task_id": task_id, "status": "failed",
            "result": "invalid job payload", "attempt_id": attempt, "fence": fence,
        })
        return
    work = pathlib.Path(tempfile.mkdtemp(prefix="projectx-daemon-"))
    os.chmod(work, 0o700)
    home = work / "home"
    tmp = work / "tmp"
    out = work / "out"
    home.mkdir()
    tmp.mkdir()
    out.mkdir()
    job_path = work / "job.json"
    job_path.write_text(json.dumps(job), encoding="utf-8")
    os.chmod(job_path, 0o600)
    worker = pathlib.Path(__file__).with_name("worker.py")
    argv = [sys.executable, str(worker), "--job", str(job_path), "--out", str(out)]
    for flag, value in limits.items():
        if value:
            argv.extend([flag, str(value)])
    proc = subprocess.Popen(
        argv,
        cwd=str(work),
        env=child_env(home, tmp),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    last_beat = 0.0
    last_progress = 0.0
    cancelled = False
    try:
        while proc.poll() is None:
            now = time.monotonic()
            if now - last_beat >= heartbeat:
                last_beat = now
                try:
                    api.call("/v1/workers/heartbeat", {"name": name})
                    renewed = api.call("/v1/workers/renew", {
                        "name": name, "task_id": task_id, "lease_seconds": lease_seconds,
                    })
                    if renewed.get("fence") != fence:
                        raise DaemonError("lease lost")
                except DaemonError:
                    proc.terminate()
                    try:
                        proc.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                    return
            if now - last_progress >= max(10, heartbeat * 2):
                last_progress = now
                try:
                    api.call("/v1/workers/progress", {
                        "name": name, "task_id": task_id, "note": "worker running",
                    })
                except DaemonError:
                    pass
            try:
                if api.call("/v1/workers/cancel", {"name": name, "task_id": task_id}).get("cancel"):
                    cancelled = True
                    proc.terminate()
                    try:
                        proc.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                    break
            except DaemonError:
                pass
            time.sleep(2)
        code = proc.wait()
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    report = {}
    patch = ""
    try:
        report = json.loads((out / "report.json").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        report = {}
    try:
        patch = (out / "patch.diff").read_text(encoding="utf-8")
    except OSError:
        patch = ""
    status = "done" if code == 0 and report.get("status") == "passed" else "failed"
    result = "worker finished" if status == "done" else "worker failed"
    if cancelled:
        status = "failed"
        result = "cancelled by owner"
    body = {
        "name": name, "task_id": task_id, "status": status, "result": result,
        "attempt_id": attempt, "fence": fence,
    }
    if patch:
        body["patch"] = patch
    try:
        api.call("/v1/workers/complete", body)
    except DaemonError:
        pass
    shutil.rmtree(work, ignore_errors=True)


def main(argv=None):
    parser = argparse.ArgumentParser(description="Project-X Linux worker daemon")
    parser.add_argument("--gateway", required=True)
    parser.add_argument("--name", required=True)
    parser.add_argument("--token-file")
    parser.add_argument("--lease-seconds", type=int, default=60)
    parser.add_argument("--heartbeat", type=int, default=15)
    parser.add_argument("--poll-seconds", type=int, default=5)
    parser.add_argument("--once", action="store_true")
    parser.add_argument("--enroll", action="store_true")
    parser.add_argument("--max-memory-mb", type=int, default=0)
    parser.add_argument("--max-cpu-seconds", type=int, default=0)
    parser.add_argument("--max-processes", type=int, default=0)
    parser.add_argument("--max-file-mb", type=int, default=0)
    args = parser.parse_args(argv)
    try:
        if not NAME.match(args.name):
            raise DaemonError("worker name is invalid")
        if not 5 <= args.lease_seconds <= 600:
            raise DaemonError("lease-seconds must be 5..600")
        if not 5 <= args.heartbeat <= 300:
            raise DaemonError("heartbeat must be 5..300")
        api = Api(gateway_url(args.gateway), token_from(args))
        registered = api.call("/v1/workers/register", {"name": args.name})
        if args.enroll:
            print(json.dumps({"worker": args.name, "id": registered.get("id")}))
            return 0
        limits = {
            "--max-memory-mb": args.max_memory_mb,
            "--max-cpu-seconds": args.max_cpu_seconds,
            "--max-processes": args.max_processes,
            "--max-file-mb": args.max_file_mb,
        }
        while True:
            api.call("/v1/workers/heartbeat", {"name": args.name})
            leased = api.call("/v1/workers/lease", {
                "name": args.name, "lease_seconds": args.lease_seconds,
            })
            task = leased.get("task")
            if task:
                run_one(
                    api, args.name, task, leased.get("attempt_id", ""),
                    leased.get("fence", 0), args.lease_seconds, args.heartbeat, limits,
                )
                if args.once:
                    return 0
            elif args.once:
                return 0
            time.sleep(max(1, args.poll_seconds))
    except DaemonError as exc:
        print("worker daemon: %s" % exc, file=sys.stderr)
        return 2
    except KeyboardInterrupt:
        return 0


if __name__ == "__main__":
    sys.exit(main())
