#!/usr/bin/env python3
"""Partition an unchanged identity suite across SDE process lifetimes."""
import hashlib
from pathlib import Path
import re
import subprocess
import sys

sde, binary, suite = sys.argv[1:]
binary = str(Path(binary).resolve())
names = subprocess.check_output([binary, suite, "--list"], text=True).splitlines()
assert names and len(names) == len(set(names)), "empty or duplicate identity cells"
# Matrix/profile names share a format/depth prefix before their decomposition.
# Verify that the prefix-filter groups partition the selected cells exactly.
def shard_prefix(name):
    if "-v" in name:
        return name.split("-v", 1)[0] + "-v"
    if "-sig" in name:
        return name.split("-sig", 1)[0] + "-sig"
    return name

filters = list(dict.fromkeys(shard_prefix(n) for n in names))
selected = [n for f in filters for n in names if n.startswith(f)]
if len(selected) != len(names) or set(selected) != set(names):
    filters = ["=" + n for n in names]
else:
    filters = ["^" + f for f in filters]
print(f"source binary sha256={hashlib.sha256(Path(binary).read_bytes()).hexdigest()} suite={suite} selected={len(names)} shards={len(filters)}", flush=True)
pattern = re.compile(r"identity cells (\d+)/(\d+) passed; agreeing rejections (\d+)/(\d+) selected")
totals = [0, 0, 0, 0]
for f in filters:
    cmd = [sde, "-spr", "--", binary, suite, f]
    print(f"SDE shard {f!r}", flush=True)
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    summaries = []
    for line in proc.stdout:
        print(line, end="", flush=True)
        if m := pattern.search(line):
            summaries.append([int(x) for x in m.groups()])
    rc = proc.wait()
    if rc or len(summaries) != 1:
        raise SystemExit(f"SDE shard {f!r} failed rc={rc}, summaries={len(summaries)}")
    totals = [a+b for a,b in zip(totals, summaries[0])]
passed, valid, rejected, count = totals
assert passed == valid and count == len(names) and valid + rejected == count, totals
print(f"SDE identity {passed}/{valid}; agreeing rejections {rejected}/{count}; shards {len(filters)}/{len(filters)}", flush=True)
