#!/usr/bin/env python3
"""Compare repeated, parity-gated zenbench runs without changing their protocol.

Ratios are descriptive: the report retains each repeat and C control movement.
It does not turn global reliability flags into confidence in a patch's effect.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
from performance_protocol import read_protocol

p = argparse.ArgumentParser()
p.add_argument("--before", type=Path, action="append", required=True)
p.add_argument("--after", type=Path, action="append", required=True)
p.add_argument("--output", type=Path, required=True)
a = p.parse_args()


def load(directory):
    plan = json.loads((directory / "plan.json").read_text())
    assert json.loads((directory / "progress.json").read_text())["stage"] == "complete"
    cells = {}
    for cell in plan:
        row = cell["input"]
        name = f"{row['id']}-{row['width']}x{row['height']}-b{cell['bpp']}-p{cell['profile']}-t{cell['threads']}"
        path = directory / name
        hashes = json.loads((path / "sha256.json").read_text())
        for filename, digest in hashes.items():
            assert hashlib.sha256((path / filename).read_bytes()).hexdigest() == digest
        result = json.loads((path / "result.json").read_text())
        assert not result["incomplete"]
        arms = {}
        for group in result["comparisons"]:
            assert group["completed_rounds"] == 30
            for arm in group["benchmarks"]:
                assert arm["summary"]["n"] == 30
                arms[group["group_name"] + "/" + arm["name"]] = arm["summary"]["median"]
        cells[name] = dict(arms=arms, stream=hashes["stream.jxs"], unreliable=result["unreliable"])
    return {"cells": plan, "ownership_protocol": read_protocol(directory)}, cells


before = [load(d) for d in a.before]
after = [load(d) for d in a.after]
assert all(plan == before[0][0] for plan, _ in before + after), "Frozen plans differ"
records = []
for name in before[0][1]:
    samples = [cells[name] for _, cells in before + after]
    assert len({s["stream"] for s in samples}) == 1, f"Encoded bytes differ: {name}"
    arms = {}
    for arm in samples[0]["arms"]:
        old = [cells[name]["arms"][arm] for _, cells in before]
        new = [cells[name]["arms"][arm] for _, cells in after]
        gm = lambda xs: math.exp(sum(math.log(x) for x in xs) / len(xs))
        arms[arm] = dict(before_median_ns=old, after_median_ns=new, before_over_after=gm(old) / gm(new))
    records.append(dict(case=name, arms=arms, unreliable_flags=sum(s["unreliable"] for s in samples)))

report = dict(
    definition="Geometric mean of repeated per-run medians; before/after >1 means candidate faster",
    before=[str(d) for d in a.before],
    after=[str(d) for d in a.after],
    cells=records,
)
with a.output.open("x") as f:
    json.dump(report, f, indent=2)
    f.write("\n")
for row in records:
    print(row["case"], {name: round(arm["before_over_after"], 6) for name, arm in row["arms"].items()})
