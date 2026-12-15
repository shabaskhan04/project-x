#!/bin/sh
set -eu
unset PROBE_URL PROBE_FILE PROBE_PEER PROBE_PORT
"$@" | python3 -c '
import json,sys
p=json.load(sys.stdin)
for key in """abi machine shell kernel cgroup pressure meminfo zram swaps selinux root su exec_tmp exec_adb cpu_parts clusters thermal battery inputs keys audio tools storage_mbps https lan mounts free""".split():
    assert key in p and (p[key] is None or isinstance(p[key],str) and p[key]), key
assert p["machine"] and p["meminfo"]
assert p["https"] is None and p["lan"] is None'
PATH=/nonexistent /bin/sh tools/probe.sh | python3 -c '
import json,sys
p=json.load(sys.stdin)
assert p and all(v is None for v in p.values())'
