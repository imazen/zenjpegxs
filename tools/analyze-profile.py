#!/usr/bin/env python3
"""Preserve text reports from successful isolated profiler recordings.

Run on the recording host under run-heavy. Failed recordings are retained and
excluded. IBS records a whole CPU; --pid prevents attributing other tasks to the
codec. Heap reports describe the entire process, including fixture setup.
"""
import argparse
import json
import os
import pathlib
import subprocess

parser = argparse.ArgumentParser()
parser.add_argument("directory", type=pathlib.Path)
parser.add_argument("--tag", required=True)
parser.add_argument("--match", default="*", help="Explicit case-directory glob")
args = parser.parse_args()
os.environ["DEBUGINFOD_URLS"] = ""

for directory in sorted(args.directory.glob(args.match)):
    progress = directory / "progress.json"
    if not progress.is_file():
        continue
    status = json.loads(progress.read_text())
    if "completed" in status and "required" in status:
        # A mixed optimization archive also contains ordinary zenbench runs.
        continue
    if status["stage"] != "complete":
        continue
    meta = json.loads((directory / "command.json").read_text())
    tool = meta["tool"]
    if tool == "heap":
        traces = list(directory.glob("heaptrack*.zst"))
        assert len(traces) == 1, traces
        command = ["heaptrack_print", "-f", str(traces[0]), "-n", "8", "-s", "2"]
    elif tool == "memory":
        pid = int((directory / "workload.pid").read_text())
        command = [
            "perf", "report", "-f", "--mem-mode", "--stdio", "--pid", str(pid),
            "-i", str(directory / "perf.data"),
            "--sort", "mem,tlb,symbol", "--percent-limit", "0.5",
        ]
    elif tool == "cpu":
        command = [
            "perf", "report", "-f", "--stdio", "--no-children",
            "-i", str(directory / "perf.data"), "--percent-limit", "0.5",
        ]
    else:
        continue
    output = directory / f"analysis-{args.tag}.txt"
    assert not output.exists(), f"Preserve existing report: {output}"
    print(directory.name, flush=True)
    with output.open("x") as report:
        subprocess.run(command, stdout=report, stderr=subprocess.STDOUT, check=True)
    assert output.stat().st_size > 0, output
