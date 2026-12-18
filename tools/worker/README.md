# Project-X Linux coding worker

This is the optional coding worker for heavy coding jobs. It can be set up
later. It runs on a Linux laptop or an Oracle Free instance. It does not run
on the A10. The phone remains
authoritative and owns the task.

## Run one job

Requires Python 3.10+ and git. The job file is owner-controlled JSON.

```bash
python3 tools/worker/worker.py --job job.json --out /private/out
```

The worker:

1. Checks the approved repository path and an explicit base commit.
2. Makes a disposable checkout in a temporary directory.
3. Removes every git remote and clears credentials from the environment.
4. Runs the optional backend argv in the checkout with the task as argv
   `{task}` or stdin. For OpenCode use `["opencode", "run", "{task}"]`.
5. Runs the owner-listed test commands as argv arrays, not through a shell.
6. Writes `patch.diff` and `report.json` into the empty output directory.

It never pushes, deploys, commits, uses a remote shell or passes gateway,
Telegram, Supabase or provider credentials. By default it tries to enter a
Linux user and network namespace. If the host does not allow that, the job is
refused unless the owner sets `"network": true` for a trusted job.

`report.json` records the base, changed files, backend output, each test result
and any error. The exit code is 0 only when the backend and every test pass.

## Test

```bash
python3 -m unittest tools/worker/test_worker.py
```

## Oracle Free or laptop setup

Install git and Python 3, clone the repository, and add `opencode` only if you
want that backend. Run the worker as an unprivileged user in a private
directory. Put the owner-controlled `job.json` there too. Do not give the
worker a personal access token. The A10 remains the place where work is queued
and approved. If the worker is offline, the task stays open on the A10. The
owner can send the same approved job to a replacement worker. The worker does
not run jobs twice by itself.
