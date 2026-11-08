#!/usr/bin/env python3
"""Trace a recorded OOMify allocation failure without replacing its artifacts."""
import argparse
import json
import os
from pathlib import Path
import shlex
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("run", type=Path)
parser.add_argument("backend", choices=("c", "rust"))
parser.add_argument("index", type=int)
parser.add_argument("output", type=Path)
parser.add_argument("--kind", choices=("encoder", "decoder"), default="encoder")
args = parser.parse_args()
run = args.run.resolve()
record = json.loads((run / "progress.json").read_text())
application = "SvtJpegxsEncApp" if args.kind == "encoder" else "SvtJpegxsDecApp"
line = next(line for line in (run / (args.backend + ".log")).read_text().splitlines()
            if line.startswith("oomify -- ") and application in line)
command = shlex.split(line)[2:]
for option in ("-b", "-o"):
    if option in command:
        command[command.index(option) + 1] = str(args.output.resolve()) + ".jxs"
tool = run / ("oomify-" + record["oomify_revision"])
env = os.environ.copy()
env["LD_LIBRARY_PATH"] = str(run / args.backend) + ":" + str(tool)
with args.output.open("x") as log:
    subprocess.run(["gdb", "--batch", "-ex", "set follow-fork-mode child",
                    "-ex", "set detach-on-fork on", "-ex", "handle SIGABRT stop print",
                    "-ex", "run", "-ex", "thread apply all bt 40", "--args",
                    str(tool / "oomify"), "-n", str(args.index), "--", *command],
                   env=env, stdout=log, stderr=subprocess.STDOUT, check=True)
