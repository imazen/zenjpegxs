#!/usr/bin/env python3
"""Heaptrack a configured reusable-output control; no latency claim is made."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

p = argparse.ArgumentParser()
p.add_argument("binary", type=Path)
p.add_argument("output", type=Path)
p.add_argument("--api", choices=["native", "job"], default="native")
p.add_argument("--frames", type=int, required=True)
p.add_argument("--profile", type=int, choices=[0, 1], required=True)
p.add_argument("--threads", type=int, choices=[0, 1, 4], required=True)
p.add_argument("--width", type=int, default=1024)
p.add_argument("--height", type=int, default=768)
p.add_argument("--depth", type=int, choices=[8, 10, 12, 14], default=8)
p.add_argument("--bpp", type=int, default=4)
p.add_argument("--slice-height", type=int, default=16)
p.add_argument("--rate-control", type=int, choices=[0, 1, 2, 3], default=1)
p.add_argument("--signs", type=int, choices=[0, 1, 2], default=0)
p.add_argument("--quantization", type=int, choices=[0, 1], default=0)
p.add_argument("--prediction", type=int, choices=[0, 1, 2], default=0)
p.add_argument("--format", choices=["rgb", "420", "422", "444", "rgba", "four", "422a", "packed"], default="rgb")
p.add_argument("--lossless", action="store_true")
p.add_argument("--packets", action="store_true")
p.add_argument("--msb", action="store_true")
a = p.parse_args()
assert a.frames > 0
assert a.width > 0 and a.height > 0 and a.slice_height > 0 and a.bpp >= 0
assert not (a.lossless and (a.packets or a.msb))
a.output.mkdir()
name = "encoder::reuse_tests::reused_output_allocation_control"
cpus = "2" if a.threads == 1 else "2,3,4,5"
command = ["taskset", "-c", cpus, "heaptrack", "-o", str(a.output / "heaptrack"), str(a.binary.resolve()), "--exact", name, "--nocapture", "--test-threads=1"]
settings = {"XS_REUSE_" + name.upper(): str(int(value) if isinstance(value, bool) else value)
            for name, value in vars(a).items() if name not in ["binary", "output"]}
env = dict(os.environ, **settings, DEBUGINFOD_URLS="")
meta = dict(command=command, tool="heap", environment=settings, binary_sha256=hashlib.sha256(a.binary.read_bytes()).hexdigest(),
            fixture="TestInput integer-pattern control; changed/repeated strided input, seeds 17/307; independent C encoder byte oracle; full configuration in environment",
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
