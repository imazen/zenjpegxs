#!/usr/bin/env python3
"""Serial Heaptrack parity gate over the frozen representative configuration plan.

Run under run-heavy. Each arm uses separate one/ten-frame processes, with the
same setup and native C byte/pixel checks. Whole-process call differences must
be zero; peak heap includes setup. This is not a latency benchmark.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

p = argparse.ArgumentParser()
p.add_argument("binary", type=Path)
p.add_argument("baseline", type=Path)
p.add_argument("output", type=Path)
p.add_argument("--source-commit", required=True)
selection = p.add_mutually_exclusive_group()
selection.add_argument("--pilot", action="store_true")
selection.add_argument("--case", help="One exact frozen configuration for regression controls")
p.add_argument("--resume", action="store_true")
a = p.parse_args()
assert re.fullmatch(r"[0-9a-f]{40}", a.source_commit), "Use the exact source commit SHA"
a.binary = a.binary.resolve()
a.baseline = a.baseline.resolve()
a.output = a.output.resolve()
driver = Path(__file__).with_name("profile-performance.py")
arms = ["rust-encode-reused", "c-encode", "rust-decode", "c-decode"]


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def save(path, value):
    temporary = path.with_name(path.name + ".part")
    temporary.write_text(json.dumps(value, indent=2) + "\n")
    temporary.replace(path)


def case_name(cell):
    r = cell["input"]
    return f'{r["id"]}-{r["width"]}x{r["height"]}-b{cell["bpp"]}-p{cell["profile"]}-t{cell["threads"]}'


plan = json.loads((a.baseline / "full-v5/plan.json").read_text())
if a.pilot:
    plan = [c for c in plan if c["input"]["id"] == "1003"
            and c["input"]["long_edge"] == "1024" and c["bpp"] == 4]
if a.case:
    plan = [cell for cell in plan if case_name(cell) == a.case]
assert len(plan) == (1 if a.case else 4 if a.pilot else 468)
binary_sha = digest(a.binary)
input_manifest = a.baseline / "input-hashes.json"
inputs = {r["path"]: r for r in json.loads(input_manifest.read_text())}
for path in {c["input"]["path"] for c in plan}:
    assert digest(a.baseline / "inputs" / path) == inputs[path]["sha256"], path
meta = dict(binary_sha256=binary_sha, source_commit=a.source_commit,
            input_manifest_sha256=digest(input_manifest), arms=arms, frames=[1, 10],
            script_sha256=digest(Path(__file__)), profiler_driver_sha256=digest(driver),
            pid=os.getpid(), started=time.time(), selection={"case": a.case, "pilot": a.pilot})
a.output.mkdir(parents=True, exist_ok=True)
if a.resume:
    assert json.loads((a.output / "plan.json").read_text()) == plan
    old = json.loads((a.output / "host.json").read_text())
    for key in ["binary_sha256", "source_commit", "input_manifest_sha256", "arms", "frames"]:
        assert old[key] == meta[key], key
    save(a.output / f"resume-{time.time_ns()}.json", meta)
else:
    assert not any(a.output.iterdir()), "Use a new directory or explicit --resume"
    save(a.output / "plan.json", plan)
    save(a.output / "host.json", meta)


def progress(stage, **kwargs):
    save(a.output / "progress.json", dict(stage=stage, pid=os.getpid(), updated=time.time(),
         required=len(plan), required_measurements=len(plan) * 8, **kwargs))


def verify(directory):
    record = json.loads((directory / "allocation.json").read_text())
    assert record["binary_sha256"] == binary_sha
    assert set(record["measurements"]) == set(arms)
    for arm in arms:
        pair = record["measurements"][arm]
        assert set(pair) == {"1", "10"}
        assert pair["1"]["calls"] == pair["10"]["calls"], (directory, arm, pair)
    for name, sha in record["hashes"].items():
        assert digest(directory / name) == sha, directory / name
    return record


records = []
try:
    for i, cell in enumerate(plan):
        r = cell["input"]
        name = case_name(cell)
        directory = a.output / name
        if (directory / "allocation.json").exists():
            assert a.resume
            records.append(verify(directory))
            continue
        if directory.exists():
            assert a.resume
            backup = a.output / "failed-attempts"
            backup.mkdir(exist_ok=True)
            directory.rename(backup / f"{name}-{time.time_ns()}")
        directory.mkdir()
        measurements = {}
        print(f"{i + 1}/{len(plan)} {name}", flush=True)
        with (directory / "driver.log").open("x") as log:
            for j, arm in enumerate(arms):
                pair = {}
                for k, frames in enumerate([1, 10]):
                    progress("running", completed=i, cell=name, arm=arm, frames=frames,
                             completed_measurements=i * 8 + j * 2 + k)
                    command = [sys.executable, str(driver), str(a.binary), str(a.baseline),
                               str(directory), "--tool", "heap", "--arm", arm,
                               "--frames", str(frames), "--tag", f"n{frames}",
                               "--id", r["id"], "--edge", r["long_edge"],
                               "--bpp", str(cell["bpp"]), "--profile", str(cell["profile"]),
                               "--threads", str(cell["threads"])]
                    subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=True)
                    case = directory / f"{name}-{arm}-heap-n{frames}"
                    status = json.loads((case / "progress.json").read_text())
                    assert status["stage"] == "complete" and status["parity_verified"]
                    assert json.loads((case / "command.json").read_text())["binary_sha256"] == binary_sha
                    traces = list(case.glob("heaptrack*.zst"))
                    assert len(traces) == 1
                    analysis = case / "heaptrack.txt"
                    with analysis.open("x") as report:
                        subprocess.run(["heaptrack_print", "-f", str(traces[0]), "--print-peaks=0", "--print-allocators=0",
                                        "--print-temporary=0",
                                        "-M", str(case / "heap.massif"), "--massif-detailed-freq", "0"],
                                       stdout=report, stderr=subprocess.STDOUT, check=True)
                    text = analysis.read_text()
                    counts = re.findall(r"^calls to allocation functions: ([0-9]+)", text, re.M)
                    peaks = re.findall(r"^peak heap memory consumption: (\S+)", text, re.M)
                    assert len(counts) == len(peaks) == 1, analysis
                    snapshots = [int(value) for value in re.findall(r"^mem_heap_B=([0-9]+)$",
                        (case / "heap.massif").read_text(), re.M)]
                    assert snapshots, case / "heap.massif"
                    pair[str(frames)] = dict(calls=int(counts[0]), peak_heap_as_printed=peaks[0],
                                            max_snapshot_heap_bytes=max(snapshots))
                assert pair["10"]["calls"] == pair["1"]["calls"], (name, arm, pair)
                measurements[arm] = pair
        hashes = {str(path.relative_to(directory)): digest(path)
                  for path in sorted(directory.rglob("*")) if path.is_file()}
        record = dict(case=name, binary_sha256=binary_sha, measurements=measurements, hashes=hashes)
        save(directory / "allocation.json", record)
        records.append(verify(directory))
        progress("running", completed=i + 1, completed_measurements=(i + 1) * 8, cell=name)
    save(a.output / "summary.json", dict(configurations=len(records), arms=arms,
         measured_pairs=len(records) * 4, additional_calls_per_pair=0,
         binary_sha256=binary_sha, source_commit=a.source_commit))
    progress("complete", completed=len(plan), completed_measurements=len(plan) * 8)
except BaseException as error:
    progress("failed", completed=len(records), error=repr(error))
    raise
print(f"VERIFIED {len(records)}/{len(plan)} configurations, {len(records) * 4} zero-allocation pairs", flush=True)
