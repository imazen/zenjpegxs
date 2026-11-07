#!/usr/bin/env python3
"""Heaptrack the private reusable-output control; no latency claim is made."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

p = argparse.ArgumentParser()
p.add_argument("binary", type=Path)
p.add_argument("output", type=Path)
p.add_argument("--frames", type=int, required=True)
p.add_argument("--profile", type=int, choices=[0, 1], required=True)
p.add_argument("--threads", type=int, choices=[1, 4], required=True)
a = p.parse_args()
assert a.frames > 0
a.output.mkdir()
name = "encoder::reuse_tests::reused_output_allocation_control"
cpus = "2" if a.threads == 1 else "2,3,4,5"
command = ["taskset", "-c", cpus, "heaptrack", "-o", str(a.output / "heaptrack"), str(a.binary.resolve()), "--exact", name, "--nocapture", "--test-threads=1"]
settings = dict(XS_REUSE_FRAMES=str(a.frames), XS_REUSE_PROFILE=str(a.profile), XS_REUSE_THREADS=str(a.threads))
env = dict(os.environ, **settings, DEBUGINFOD_URLS="")
meta = dict(command=command, tool="heap", environment=settings, binary_sha256=hashlib.sha256(a.binary.read_bytes()).hexdigest(),
            fixture="TestInput integer-pattern control; changed and repeated strided RGB8, 1024x768; independent C encoder byte oracle",
            profile=a.profile, threads=a.threads, frames=a.frames, cpu_set=cpus)
(a.output / "command.json").write_text(json.dumps(meta, indent=2) + "\n")
with (a.output / "stdout.log").open("x") as log:
    child = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT, env=env)
    (a.output / "progress.json").write_text(json.dumps(dict(stage="running", pid=child.pid)) + "\n")
    result = child.wait()
output = (a.output / "stdout.log").read_text()
(a.output / "progress.json").write_text(json.dumps(dict(stage="recorded" if result == 0 else "failed", pid=child.pid, returncode=result)) + "\n")
# Heaptrack's startup notice can interleave between libtest's name and "ok".
assert result == 0 and "running 1 test" in output and "test " + name + " ... " in output and "test result: ok. 1 passed; 0 failed; 0 ignored;" in output, a.output / "stdout.log"
assert len(list(a.output.glob("heaptrack*.zst"))) == 1
(a.output / "progress.json").write_text(json.dumps(dict(stage="complete", pid=child.pid, returncode=0, parity_verified=True)) + "\n")
print("VERIFIED", a.output, flush=True)
