#!/usr/bin/env python3
"""Project-X Linux coding worker.

Runs one approved repository job in a disposable checkout, optionally calls an
owner-chosen coding backend, runs owner-chosen test commands, and returns a
patch and a JSON report. It never pushes, deploys, reads gateway credentials or
runs a remote shell. Network access is denied by default with a user+network
namespace when the host allows it.

Job JSON fields:
  repo            absolute path to an existing git repository
  base            optional commit/tag/branch (default HEAD)
  task            coding task text, 1..4000 characters
  backend         optional argv array run in the checkout. If an item is
                  "{task}", it is replaced by the task; otherwise the task is
                  sent on stdin. OpenCode example: ["opencode", "run", "{task}"]
  tests           optional list of argv arrays, at most 8
  timeout_seconds total timeout, 1..600 (default 120)
  network         bool, default false. true allows network in the checkout.
"""
import argparse
import json
import os
import pathlib
import resource
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

MAX_OUTPUT = 64 * 1024
MAX_PATCH = 512 * 1024
MAX_TASK = 4000
DEFAULT_PATH = "/usr/local/bin:/usr/bin:/bin"
LIMITS = {}


def set_limits(limits):
    """Apply optional per-child resource limits. Zero means no limit."""
    global LIMITS
    clean = {}
    for key, value in (limits or {}).items():
        if value is None:
            continue
        if not isinstance(value, int) or isinstance(value, bool) or value < 0:
            raise WorkerError("resource limits must be non-negative integers")
        if value:
            clean[key] = value
    LIMITS = clean


def _apply_limits():
    for key, value in LIMITS.items():
        if key == "memory_mb":
            resource.setrlimit(resource.RLIMIT_AS, (value * 1024 * 1024, value * 1024 * 1024))
        elif key == "cpu_seconds":
            resource.setrlimit(resource.RLIMIT_CPU, (value, value))
        elif key == "processes":
            resource.setrlimit(resource.RLIMIT_NPROC, (value, value))
        elif key == "file_mb":
            resource.setrlimit(resource.RLIMIT_FSIZE, (value * 1024 * 1024, value * 1024 * 1024))


class WorkerError(Exception):
    pass


def safe_argv(value, limit, label):
    if not isinstance(value, list) or not value or len(value) > limit:
        raise WorkerError("%s must be a non-empty argv array" % label)
    out = []
    for item in value:
        if not isinstance(item, str) or not item or len(item) > 512 or "\x00" in item:
            raise WorkerError("%s has an invalid argument" % label)
        out.append(item)
    return out


def validate_job(job):
    if not isinstance(job, dict):
        raise WorkerError("job must be a JSON object")
    repo = job.get("repo")
    if not isinstance(repo, str) or not os.path.isabs(repo) or "\x00" in repo:
        raise WorkerError("repo must be an absolute path")
    repo = os.path.realpath(repo)
    if not os.path.isdir(repo):
        raise WorkerError("repo does not exist")
    task = job.get("task")
    if not isinstance(task, str) or not task.strip() or len(task) > MAX_TASK:
        raise WorkerError("task must be 1..%d characters" % MAX_TASK)
    base = job.get("base", "HEAD")
    if not isinstance(base, str) or not base or len(base) > 128 or base.startswith("-"):
        raise WorkerError("base is invalid")
    timeout = job.get("timeout_seconds", 120)
    if not isinstance(timeout, int) or isinstance(timeout, bool) or not 1 <= timeout <= 600:
        raise WorkerError("timeout_seconds must be 1..600")
    network = job.get("network", False)
    if not isinstance(network, bool):
        raise WorkerError("network must be true or false")
    backend = job.get("backend")
    if backend is not None:
        backend = safe_argv(backend, 32, "backend")
    tests = job.get("tests", [])
    if not isinstance(tests, list) or len(tests) > 8:
        raise WorkerError("tests must be an array of at most 8 commands")
    tests = [safe_argv(t, 32, "test") for t in tests]
    return {
        "repo": repo,
        "base": base,
        "task": task,
        "backend": backend,
        "tests": tests,
        "timeout_seconds": timeout,
        "network": network,
    }


def clean_env(home, tmp):
    return {
        "PATH": DEFAULT_PATH,
        "HOME": str(home),
        "TMPDIR": str(tmp),
        "LANG": "C",
        "LC_ALL": "C",
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_TERMINAL_PROMPT": "0",
        "GIT_ASKPASS": "/bin/false",
        "GIT_AUTHOR_NAME": "Project-X Worker",
        "GIT_AUTHOR_EMAIL": "worker@localhost",
        "GIT_COMMITTER_NAME": "Project-X Worker",
        "GIT_COMMITTER_EMAIL": "worker@localhost",
    }


def _unshare_probe(extra):
    if not shutil.which("unshare"):
        return False
    try:
        probe = subprocess.run(
            ["unshare", "--user", "--map-root-user", *extra, "true"],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=2,
            env={"PATH": DEFAULT_PATH},
        )
    except (OSError, subprocess.SubprocessError):
        return False
    return probe.returncode == 0


def network_prefix():
    """Return an argv prefix that isolates network access, or None."""
    if not _unshare_probe(["--net"]):
        return None
    return ["unshare", "--user", "--map-root-user", "--net"]


# Build a minimal read-only root inside user+mount namespaces, mount only the
# approved disposable checkout writable at /work, and chroot into it. Host home
# directories, /tmp, /workspace and unrelated files are absent.
SANDBOX_SCRIPT = r'''
set -eu
root="$1"; work="$2"; shift 2
[ -d "$root" ] && [ -d "$work" ]
fail() { echo "worker sandbox: $1" >&2; exit 70; }
mount -t tmpfs tmpfs "$root" || fail "cannot mount tmpfs root"
for d in usr bin sbin lib lib64 etc opt; do
  if [ -e "/$d" ]; then
    mkdir -p "$root/$d"
    mount --bind "/$d" "$root/$d" 2>/dev/null || true
    mount -o remount,ro,bind "$root/$d" 2>/dev/null || true
  fi
done
mkdir -p "$root/proc" "$root/dev" "$root/tmp/home" "$root/work"
mount -t proc proc "$root/proc" 2>/dev/null || echo "worker sandbox: proc not mounted" >&2
mount --bind /dev "$root/dev" 2>/dev/null || true
mount --bind "$work" "$root/work" || fail "cannot mount checkout"
chmod 1777 "$root/tmp"
cd "$root"
PATH="$PATH:/usr/sbin:/sbin"
chroot "$root" /bin/sh -c 'cd /work; export HOME=/tmp/home TMPDIR=/tmp; exec "$@"' sandbox "$@"
'''


def sandbox_prefix(work_root, checkout, network):
    """Return a filesystem-isolated argv prefix, or None if unsupported."""
    # Mounting a fresh procfs needs a PID namespace owned by the user
    # namespace (user_namespaces(7)), so the sandbox owns one via --pid --fork.
    extra = ["--mount", "--pid", "--fork"] + ([] if network else ["--net"])
    if not _unshare_probe(extra):
        return None
    root = work_root / "sandbox-root"
    root.mkdir(mode=0o700, exist_ok=True)
    prefix = ["unshare", "--user", "--map-root-user", *extra, "/bin/sh", "-c", SANDBOX_SCRIPT, "sandbox", str(root), str(checkout)]
    return prefix


def bounded_run(argv, cwd, env, timeout, stdin_bytes=None, prefix=None):
    """Run one child with bounded captured output and reliable termination.

    Output is read by two threads and capped at MAX_OUTPUT bytes per stream, so
    a noisy child cannot exhaust memory. A timeout kills the whole process
    group, including children the backend started.
    """
    if timeout <= 0:
        raise WorkerError("timeout reached")
    cmd = (prefix or []) + argv
    try:
        proc = subprocess.Popen(
            cmd,
            cwd=cwd,
            env=env,
            stdin=subprocess.PIPE if stdin_bytes is not None else subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
            preexec_fn=_apply_limits if LIMITS else None,
        )
    except FileNotFoundError:
        return 127, "", "command not found: %s" % argv[0]

    def reader(stream):
        chunks = []
        size = 0
        while True:
            data = stream.read(4096)
            if not data:
                break
            if size < MAX_OUTPUT:
                keep = data[: MAX_OUTPUT - size]
                chunks.append(keep)
                size += len(keep)
        try:
            stream.close()
        except OSError:
            pass
        return b"".join(chunks)

    results = [b"", b""]

    def read_into(stream, index):
        results[index] = reader(stream)

    out_threads = []
    for index, stream in enumerate((proc.stdout, proc.stderr)):
        t = threading.Thread(target=read_into, args=(stream, index), daemon=True)
        t.start()
        out_threads.append(t)
    if stdin_bytes is not None and proc.stdin is not None:
        try:
            proc.stdin.write(stdin_bytes)
            proc.stdin.close()
        except (BrokenPipeError, OSError):
            pass
    timed_out = False
    try:
        proc.wait(timeout=timeout)
    except subprocess.TimeoutExpired:
        timed_out = True
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except (ProcessLookupError, PermissionError):
            proc.kill()
        proc.wait()
    for t in out_threads:
        t.join(timeout=5)
    stdout = results[0].decode("utf-8", "replace")
    stderr = results[1].decode("utf-8", "replace")
    if timed_out:
        return 124, stdout, stderr + "\ntimeout"
    return proc.returncode, stdout, stderr


def run_job(job, out_dir, limits=None):
    set_limits(limits)
    spec = validate_job(job)
    deadline = time.monotonic() + spec["timeout_seconds"]
    out = pathlib.Path(out_dir)
    if out.exists() and any(out.iterdir()):
        raise WorkerError("output directory must be empty")
    out.mkdir(parents=True, exist_ok=True)

    prefix = None
    if not spec["network"]:
        prefix = network_prefix()
        if prefix is None:
            raise WorkerError(
                "network isolation is unavailable; use a host with user namespaces or set network true"
            )

    work_root = pathlib.Path(tempfile.mkdtemp(prefix="projectx-worker-"))
    os.chmod(work_root, 0o700)
    checkout = work_root / "repo"
    home = work_root / "home"
    tmp = work_root / "tmp"
    home.mkdir()
    tmp.mkdir()
    env = clean_env(home, tmp)
    sandbox = sandbox_prefix(work_root, checkout, spec["network"])
    if sandbox is None:
        shutil.rmtree(work_root, ignore_errors=True)
        raise WorkerError("filesystem isolation is unavailable on this host")
    report = {
        "status": "failed",
        "base": spec["base"],
        "changed_files": [],
        "backend": {"ran": False, "returncode": None, "output": ""},
        "tests": [],
        "error": None,
    }
    try:
        left = max(1, int(deadline - time.monotonic()))
        code, _, err = bounded_run(
            ["git", "clone", "--quiet", "--no-hardlinks", "--no-checkout", spec["repo"], str(checkout)],
            work_root,
            env,
            min(left, 30),
            prefix=prefix,
        )
        if code != 0:
            raise WorkerError("git clone failed: %s" % err.strip()[:300])
        code, _, err = bounded_run(
            ["git", "checkout", "--quiet", "--detach", spec["base"]],
            checkout,
            env,
            max(1, min(int(deadline - time.monotonic()), 30)),
            prefix=prefix,
        )
        if code != 0:
            raise WorkerError("base checkout failed: %s" % err.strip()[:300])
        # Remove every remote so the backend cannot push or fetch.
        code, _, _ = bounded_run(
            ["git", "remote", "remove", "origin"],
            checkout,
            env,
            max(1, min(int(deadline - time.monotonic()), 10)),
            prefix=prefix,
        )
        if code != 0:
            raise WorkerError("could not remove the git remote")
        if spec["backend"]:
            args = [spec["task"] if a == "{task}" else a for a in spec["backend"]]
            send_task = "{task}" not in spec["backend"]
            left = int(deadline - time.monotonic())
            code, stdout, stderr = bounded_run(
                args,
                checkout,
                env,
                left,
                stdin_bytes=spec["task"].encode() if send_task else b"",
                prefix=sandbox,
            )
            report["backend"] = {
                "ran": True,
                "returncode": code,
                "output": (stdout + ("\n" + stderr if stderr else ""))[:8000],
            }
            if code != 0:
                raise WorkerError("backend failed with code %d" % code)
        for argv in spec["tests"]:
            left = int(deadline - time.monotonic())
            code, stdout, stderr = bounded_run(
                argv,
                checkout,
                env,
                left,
                prefix=sandbox,
            )
            report["tests"].append(
                {
                    "command": shlex.join(argv),
                    "returncode": code,
                    "output": (stdout + ("\n" + stderr if stderr else ""))[:4000],
                }
            )
            if code != 0:
                raise WorkerError("test failed: %s" % shlex.join(argv))
        # Track untracked files so the patch includes new source files.
        bounded_run(
            ["git", "add", "-N", "."],
            checkout,
            env,
            max(1, min(int(deadline - time.monotonic()), 10)),
            prefix=prefix,
        )
        code, diff, err = bounded_run(
            ["git", "diff", "--no-color", "--no-ext-diff", "--binary", "HEAD"],
            checkout,
            env,
            max(1, min(int(deadline - time.monotonic()), 30)),
            prefix=prefix,
        )
        if code != 0:
            raise WorkerError("diff failed: %s" % err.strip()[:300])
        if len(diff.encode("utf-8")) > MAX_PATCH:
            raise WorkerError("patch is larger than %d bytes" % MAX_PATCH)
        code, names, _ = bounded_run(
            ["git", "diff", "--name-only", "HEAD"],
            checkout,
            env,
            max(1, min(int(deadline - time.monotonic()), 10)),
            prefix=prefix,
        )
        if code != 0:
            raise WorkerError("changed file list failed")
        report["changed_files"] = [n for n in names.splitlines() if n][:200]
        (out / "patch.diff").write_text(diff, encoding="utf-8")
        os.chmod(out / "patch.diff", 0o600)
        report["status"] = "passed"
    except WorkerError as exc:
        report["error"] = str(exc)
    finally:
        shutil.rmtree(work_root, ignore_errors=True)
    report_path = out / "report.json"
    report_path.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    os.chmod(report_path, 0o600)
    return report


def main(argv=None):
    parser = argparse.ArgumentParser(description="Project-X isolated Linux coding worker")
    parser.add_argument("--job", required=True, help="path to the job JSON file")
    parser.add_argument("--out", required=True, help="empty directory for patch.diff and report.json")
    parser.add_argument("--max-memory-mb", type=int, default=0)
    parser.add_argument("--max-cpu-seconds", type=int, default=0)
    parser.add_argument("--max-processes", type=int, default=0)
    parser.add_argument("--max-file-mb", type=int, default=0)
    args = parser.parse_args(argv)
    try:
        raw = pathlib.Path(args.job).read_bytes()
        if len(raw) > 16 * 1024:
            raise WorkerError("job file is too large")
        job = json.loads(raw.decode("utf-8"))
        limits = {
            "memory_mb": args.max_memory_mb,
            "cpu_seconds": args.max_cpu_seconds,
            "processes": args.max_processes,
            "file_mb": args.max_file_mb,
        }
        report = run_job(job, args.out, limits)
    except (OSError, ValueError, WorkerError) as exc:
        print("worker: %s" % exc, file=sys.stderr)
        return 2
    print(json.dumps({"status": report["status"], "error": report["error"]}))
    return 0 if report["status"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
