#!/usr/bin/env bash
set -euo pipefail
umask 077
exec python -B "$(dirname "$0")/../training/kaggle_job.py" "$@"
