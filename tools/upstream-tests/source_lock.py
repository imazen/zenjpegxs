#!/usr/bin/env python3
"""Detect upstream test changes before reusing reviewed candidate bindings.

The lock inventories source, not coverage. Updating it does not approve a new
binding or establish assertion parity: coverage.py owns execution accounting.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[2]
LOCK = Path(__file__).with_name("upstream-tests.lock.json")


def snapshot(reference, revision):
    return {"revision": revision, "files": {
        str(p.relative_to(reference)): hashlib.sha256(p.read_bytes()).hexdigest()
        for p in sorted((reference / "tests").rglob("*")) if p.is_file()
    }}


def check(reference, lock=LOCK):
    expected = json.loads(lock.read_text())
    revision = (ROOT / "reference/upstream-revision.txt").read_text().strip()
    actual = snapshot(reference, revision)
    changes = []
    if expected["revision"] != actual["revision"]:
        changes.append("upstream revision")
    old, new = expected["files"], actual["files"]
    for name in sorted(old.keys() | new.keys()):
        if old.get(name) != new.get(name):
            changes.append(name)
    if changes:
        raise ValueError("Upstream tests changed; review candidate bindings, assertions and coverage mappings "
                         "before updating the source lock:\n" + "\n".join(changes))
    if not new:
        raise ValueError("Missing upstream test sources")
    return actual


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("--write-candidate", type=Path,
                        help="Write a fresh proposed lock for explicit source/binding review")
    parser.add_argument("--revision",help="Candidate's immutable 40-digit Git revision; requires --write-candidate")
    args = parser.parse_args()
    if args.revision and (not args.write_candidate or not re.fullmatch(r"[0-9a-f]{40}",args.revision)):
        parser.error("--revision requires --write-candidate and a full lowercase Git SHA")
    if args.write_candidate:
        # Exclusive create protects earlier inventories/results from overwrite.
        with args.write_candidate.open("x") as output:
            json.dump(snapshot(args.reference,
                args.revision or (ROOT / "reference/upstream-revision.txt").read_text().strip()),output,indent=2)
            output.write("\n")
    else:
        locked = check(args.reference)
        print(f"{len(locked['files'])} upstream test files match {locked['revision']}")


if __name__ == "__main__":
    main()
