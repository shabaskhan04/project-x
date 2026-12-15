"""Private Stage 14 job controller. Only the Kaggle CLI handles authentication."""
import argparse
import datetime
import fcntl
import json
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import time

from gen_dataset import contract, digest, validate

HERE = Path(__file__).resolve().parent
HOME = Path.home()
BASE = HOME / "jarvis-bundle"
BUNDLE = BASE / "jarvis-training"
RUNS = HOME / "jarvis-runs"
KERNEL = BASE / "kernel"
FILES = ("schema.json", "train.jsonl", "dev.jsonl", "test.jsonl")
LIMIT = 14 * 3600


def log(message):
    line = f"{datetime.datetime.now().astimezone().isoformat(timespec='seconds')} {message}"
    print(line, flush=True)
    with (RUNS / "kaggle_train.log").open("a") as f:
        print(line, file=f)


def cli(*args, cwd=None, timeout=120):
    # Never pass through CLI diagnostics, headers, configuration or signed URLs.
    try:
        proc = subprocess.run(["kaggle", *args], cwd=cwd, capture_output=True,
                              timeout=timeout, text=True, errors="replace")
    except subprocess.TimeoutExpired:
        return False, "timeout"
    # Do not mix local CLI warnings with the kernel log or status payload.
    return proc.returncode == 0, proc.stdout if proc.returncode == 0 else proc.stdout + "\n" + proc.stderr


def verify():
    data = BUNDLE / "data"
    for path in [*(data / f for f in FILES), BUNDLE / "train_lora.py", BUNDLE / "gen_dataset.py"]:
        if not path.is_file() or not path.stat().st_size or path.is_symlink():
            raise SystemExit(f"Missing, linked or empty bundle file: {path}")
    for name in ("train_lora.py", "gen_dataset.py"):
        if digest(BUNDLE / name) != digest(HERE / name):
            raise SystemExit(f"Stale bundle. Copy training/{name} to {BUNDLE} first.")
    check = subprocess.run([sys.executable, HOME / "checkdata.py", data],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=180)
    if check.returncode:
        raise SystemExit("Bundle check failed. Inspect ~/checkdata.py and regenerate data before uploading.")
    schema = contract()
    if json.loads((data / FILES[0]).read_text()) != schema:
        raise SystemExit("Bundle schema differs from Rust export.")
    for name, expected in zip(FILES[1:], (18400, 2300, 2300)):
        with (data / name).open() as source:
            count = 0
            for count, line in enumerate(source, 1):
                validate(schema, json.loads(line))
            if count != expected:
                raise SystemExit(f"Unexpected row count in {name}. Expected {expected}.")
    return {name: digest(data / name) for name in FILES}


def upload(user, folder):
    slug = folder.name
    ref = f"{user}/{slug}"
    meta = folder / "dataset-metadata.json"
    ok, result = cli("datasets", "metadata", ref, "-p", str(folder))
    if ok and meta.is_file():
        metadata = json.loads(meta.read_text())
        info = metadata.get("info", metadata)
        if (not isinstance(info, dict) or info.get("isPrivate") is not True
                or metadata.get("isPrivate", True) is not True):
            raise SystemExit(f"Cannot confirm {ref} is private. Upload stopped.")
        action = ["version", "-m", "Stage 14 checkpoint" if slug == "jarvis-resume" else "Stage 14 bundle"]
    elif re.search(r"\b403\b|forbidden", result, re.I):
        # Kaggle can hide a nonexistent slug behind a 403. Require an
        # authenticated empty result and use create only, never version.
        listed, owned = cli("datasets", "list", "--mine", "--search", slug, "--format", "json")
        if not listed or owned.strip().lower().rstrip(".") not in ("no datasets found", "[]"):
            raise SystemExit(f"Kaggle denied metadata access (403) for {ref}. "
                             "Check ownership and private visibility in Your Datasets. No upload attempted.")
        action = ["create"]
    elif re.search(r"\b404\b|dataset not found", result, re.I):
        action = ["create"]
    else:
        raise SystemExit(f"Cannot determine privacy or existence of {ref}.")
    meta.write_text(json.dumps(dict(id=ref, title=slug.replace("-", " ").title(),
                                    licenses=[{"name": "other"}], isPrivate=True)))
    log(f"Private dataset {action[0]} {ref}")
    ok, result = cli("datasets", *action, "-p", ".", "--dir-mode", "zip", cwd=folder, timeout=1800)
    if not ok or not re.search(r"being created|successfully created", result, re.I):
        raise SystemExit(f"Dataset {action[0]} failed for {ref}. Check ownership and permissions.")
    for _ in range(60):
        ok, result = cli("datasets", "status", ref)
        if ok and result.strip().lower().split(".")[-1] == "ready":
            return
        if ok and result.strip().lower() in ("error", "failed"):
            break
        time.sleep(10)
    raise SystemExit(f"Dataset {ref} did not become ready.")


def notebook(user, mode, resume):
    nb = json.loads((HERE / "jarvis_kaggle.ipynb").read_text())
    nb["cells"] = nb["cells"][:2]  # Exclude the optional Hub upload.
    code = f'''import os
os.environ["CUDA_VISIBLE_DEVICES"] = "0"
os.environ["ACCELERATE_MIXED_PRECISION"] = "fp16"
import sys, shutil
from pathlib import Path
import torch
assert torch.cuda.device_count() == 1, "Select a GPU and restart the session"
def mount(slug):
    root = Path("/kaggle/input")
    for p in (root / slug, root / "datasets" / "{user}" / slug):
        if p.is_dir():
            return p
    raise FileNotFoundError(slug)
bundle = mount("jarvis-training")
sys.path.insert(0, str(bundle))
from train_lora import train
out = Path("/kaggle/working/multi")
if {resume}:
    shutil.copytree(mount("jarvis-resume") / "multi", out)
train(bundle / "data", out, "multi", "Qwen/Qwen2.5-0.5B-Instruct", False, kaggle_mode="{mode}")
'''
    nb["cells"][1]["source"] = code.splitlines(keepends=True)
    sources = [f"{user}/jarvis-training"]
    if resume:
        sources.append(f"{user}/jarvis-resume")
    meta = dict(id=f"{user}/jarvis-train", title="Jarvis Train", code_file="jarvis_kaggle.ipynb",
                language="python", kernel_type="notebook", is_private=True,
                enable_gpu=True, enable_internet=True, dataset_sources=sources)
    KERNEL.mkdir(exist_ok=True)
    for name, content in ((meta["code_file"], nb), ("kernel-metadata.json", meta)):
        (KERNEL / name).write_text(json.dumps(content, indent=2))


def download(ref, dest, *options):
    # CLI also writes the entire notebook log, even with --file-pattern.
    # Discard it. Failure diagnostics go through the separate filtered logs path.
    dest.mkdir(exist_ok=True)
    sink = dest / "jarvis-train.log"
    if not sink.is_symlink():
        sink.symlink_to("/dev/null")
    if sink.readlink() != Path("/dev/null"):
        raise SystemExit("Unexpected log destination.")
    try:
        ok, _ = cli("kernels", "output", ref, "-p", str(dest), *options, timeout=3600)
        return ok
    finally:
        sink.unlink()


def push(user, mode, resume, hashes):
    ref = f"{user}/jarvis-train"
    with tempfile.TemporaryDirectory(dir=BASE) as tmp:
        folder = Path(tmp) / "jarvis-training"
        (folder / "data").mkdir(parents=True)
        for name in FILES:
            shutil.copyfile(BUNDLE / "data" / name, folder / "data" / name)
        for name in ("train_lora.py", "gen_dataset.py"):
            shutil.copyfile(HERE / name, folder / name)
        if resume:
            saved = Path(tmp) / "previous"
            ok = download(ref, saved, "--file-pattern",
                        r"^multi/(run\.json|checkpoint-\d+/)")
            multi = saved / "multi"
            if not ok or not (multi / "run.json").is_file() or not any(multi.glob("checkpoint-*/trainer_state.json")):
                raise SystemExit("No saved multi checkpoint to resume. Save a version with outputs first.")
            if json.loads((multi / "run.json").read_text())["hashes"] != hashes:
                raise SystemExit("Checkpoint and training data hashes differ.")
            previous = Path(tmp) / "jarvis-resume"
            previous.mkdir()
            multi.rename(previous / "multi")
            upload(user, previous)
        upload(user, folder)
    notebook(user, mode, resume)
    pending = RUNS / "push-pending"
    pending.touch(exist_ok=False)
    ok, result = cli("kernels", "push", "-p", str(KERNEL), "-t", str(LIMIT))
    version = re.search(r"Kernel version (\d+) successfully pushed", result)
    if not ok or not version:
        reason = next((reason for pattern, reason in [
            ("verif", "Account verification required"), ("403|forbidden|permission|denied", "Permission denied"),
            ("401|unauthorized", "Unauthorized"), ("quota", "GPU quota unavailable")]
            if re.search(pattern, result, re.I)), "Push was not confirmed")
        if reason != "Push was not confirmed" or "Kernel push error:" in result:
            pending.unlink()
        raise SystemExit(f"Kaggle push error: {reason}. Check Kaggle Settings → account/phone verification "
                         "and GPU quota. On Kaggle Code, check for an existing run first. If absent, import "
                         f"{KERNEL}/jarvis_kaggle.ipynb as a private Jarvis Train notebook, "
                         "attach jarvis-training" + (" and jarvis-resume" if resume else "") +
                         ", enable Internet and GPU, then Save Version → Save & Run All.")
    return f"{ref}/{version[1]}"


def poll(ref, deadline):
    delay = 60
    while (remaining := deadline - time.time()) > 0:
        ok, result = cli("kernels", "status", ref, timeout=min(60, remaining))
        match = re.search(r'has status "(?:\w+\.)?(\w+)"', result, re.I)
        status = match[1].lower() if ok and match else ""
        if status in ("complete", "error", "cancelled", "canceled", "cancel_acknowledged", "failed"):
            log(f"{ref} {status}")
            return status
        if status in ("queued", "pending", "running", "starting", "new_script", "cancel_requested"):
            log(f"{ref} {status}")
            delay = 60
        else:
            log(f"Status unavailable. Retrying in {delay}s.")
        time.sleep(max(0, min(delay, deadline - time.time())))
        if status not in ("queued", "pending", "running", "starting", "new_script", "cancel_requested"):
            delay = min(900, delay * 2)
    raise SystemExit("14-hour polling limit reached. Check Kaggle before starting another job.")


def failure_tail(result):
    # Kaggle may return a JSON array of stream events instead of plain lines.
    try:
        events = json.loads(result)
    except ValueError:
        events = None
    if isinstance(events, list) and all(isinstance(e, dict) for e in events):
        result = "\n".join(str(e.get("data", "")).rstrip() for e in events)
    for line in result.splitlines()[-40:]:
        if re.search(r"token|secret|passwd|password|authorization|bearer|api.key|credential|cookie|https?://|kgat_|[A-Za-z0-9_-]{32}", line, re.I):
            yield "[sensitive line omitted]"
        else:
            yield "".join(c for c in line if c.isprintable())


def finish(state, active):
    ref = state["ref"]
    if not state.get("complete"):
        status = poll(ref, state["deadline"])
    else:
        status = "complete"
    dest = RUNS / state["name"]
    if status != "complete":
        ok, result = cli("kernels", "logs", ref)
        if ok:
            lines = list(failure_tail(result))
            dest.mkdir(exist_ok=True)
            (dest / "failure.log").write_text("\n".join(lines))
            print(*lines, sep="\n")
            active.unlink()
        raise SystemExit("Training failed." if ok else "Log download failed. Re-run to retry.")
    state["complete"] = True
    save_state(active, state)
    ok = download(ref, dest, "--force", "--file-pattern", r"^multi/")
    run = dest / "multi"
    for path in (run / "run.json", run / "adapter/adapter_config.json", run / "adapter/adapter_model.safetensors"):
        if not ok or not path.is_file() or not path.stat().st_size:
            raise SystemExit("Missing adapter or run.json. Re-run to retry the download.")
    if json.loads((run / "run.json").read_text())["hashes"] != state["hashes"]:
        raise SystemExit("Downloaded run does not match the submitted data.")
    active.unlink()
    log(f"Verified {run}")
    print(shlex.join(["scripts/exam.sh", str(run)]))


def save_state(active, state):
    active.with_suffix(".tmp").write_text(json.dumps(state))
    active.with_suffix(".tmp").replace(active)


def main():
    parser = argparse.ArgumentParser()
    modes = parser.add_mutually_exclusive_group()
    for name in ("smoke", "full"):
        modes.add_argument("--" + name, action="store_const", const=name, dest="mode")
    parser.add_argument("--resume", action="store_true")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()
    mode = args.mode or "smoke"
    if args.dry_run:
        print(f"python {HOME}/checkdata.py {BUNDLE}/data\nkaggle config view (username only)")
        if args.resume:
            print("kaggle kernels output <user>/jarvis-train -p <saved> (multi checkpoint)")
        for slug in ["jarvis-training"] + (["jarvis-resume"] if args.resume else []):
            print(f"kaggle datasets metadata <user>/{slug}\ncd <staged>/{slug}")
            print("kaggle datasets create -p . --dir-mode zip OR kaggle datasets version -m 'Stage 14' -p . --dir-mode zip")
            print(f"kaggle datasets status <user>/{slug}")
        print(f"{mode} multi, fp16, one GPU, {'20 steps' if mode == 'smoke' else '3 epochs'}")
        print(f"kaggle kernels push -p {KERNEL} -t {LIMIT}\nkaggle kernels status <user>/jarvis-train/<version> (60s)")
        print(f"kaggle kernels output <user>/jarvis-train/<version> -p {RUNS}/<name> OR kaggle kernels logs <user>/jarvis-train/<version>")
        return
    RUNS.mkdir(exist_ok=True)
    with (RUNS / ".train.lock").open("w") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise SystemExit("Already running in another terminal.") from None
        active = RUNS / "active.json"
        if active.exists():
            (RUNS / "push-pending").unlink(missing_ok=True)
            log("Reattaching to the previously submitted version.")
            state = json.loads(active.read_text())
            if state["deadline"] <= time.time() and not state.get("complete"):
                # A new invocation may check again after the original 14-hour timeout.
                state["deadline"] = time.time() + LIMIT
                save_state(active, state)
            finish(state, active)
            return
        pending = RUNS / "push-pending"
        if pending.exists():
            raise SystemExit(f"Earlier push was interrupted. Check Jarvis Train versions on Kaggle before "
                             f"retrying. Remove {pending} only after ruling out a running submission.")
        hashes = verify()
        ok, config = cli("config", "view")
        user = re.search(r"(?im)^\s*-?\s*username:\s*([a-z0-9_-]+)[ \t]*$", config)
        username = user[1] if user else ""
        del config, user
        if not ok or username.lower() in ("", "none"):
            raise SystemExit("Cannot determine username from kaggle config view.")
        log(f"Preparing {mode} multi training")
        ref = push(username, mode, args.resume, hashes)
        state = dict(ref=ref, hashes=hashes, deadline=time.time()+LIMIT,
                     name=f"{mode}-v{ref.split('/')[-1]}-{int(time.time())}")
        save_state(active, state)
        pending.unlink()
        log(f"Submitted {ref}")
        finish(state, active)


if __name__ == "__main__":
    try:
        main()
    except SystemExit as exc:
        if isinstance(exc.code, str) and RUNS.is_dir():
            log(exc.code)
            sys.exit(1)
        raise
    except (OSError, ValueError, KeyError, AttributeError, TypeError, subprocess.SubprocessError) as exc:
        sys.exit(f"Training workflow stopped ({type(exc).__name__}). Check CLI installation, bundle and permissions.")
