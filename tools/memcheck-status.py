#!/usr/bin/env python3
"""Inspect a recorded local Memcheck run and update its durable progress record."""
import argparse
import datetime
import json
import pathlib
import re

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("log_dir", type=pathlib.Path)
args = parser.parse_args()
root = args.log_dir.resolve()
record_path = root / "progress.json"
record = json.loads(record_path.read_text())
unit = (root / "full-unit.log").read_text(errors="replace")
memcheck = (root / "memcheck.log").read_text(errors="replace")
pid = record["pid"]
proc = pathlib.Path("/proc") / str(pid)
footer = re.search(r"run-heavy: done rc=(\d+)", unit)
if footer:
    state = "complete" if int(footer[1]) == 0 else "failed"
else:
    try:
        argv = (proc / "cmdline").read_bytes().split(b"\0")
        expected = f"--log-file={root / 'memcheck.log'}".encode()
        if expected not in argv:
            raise SystemExit(f"PID {pid} no longer belongs to the recorded Memcheck run")
        status = (proc / "status").read_text()
        state = "stopped" if re.search(r"^State:\s+[Tt]", status, re.M) else "running"
    except FileNotFoundError:
        state = "exited-without-completion-footer"

record.update(
    run_state=state,
    last_checked_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
    tests_passed=unit.count("[       OK ]"),
    tests_failed=len(re.findall(r"^\[  FAILED  \].* \(\d+ ms\)$", unit, re.M)),
    active_test=unit.splitlines()[-1],
    memcheck_log_bytes=len(memcheck.encode()),
    error_reports=len(re.findall(
        r"==\d+== (?:Invalid |Conditional |Use of |Syscall |Mismatched |Source and destination|Jump to |Argument |Fishy value|Bad alignment)",
        memcheck,
    )),
)
if footer:
    record["exit_code"] = int(footer[1])
    record["stage"] = "full upstream Memcheck completed" if state == "complete" else "full upstream Memcheck failed"
record_path.write_text(json.dumps(record, indent=2) + "\n")
print(json.dumps({key: record[key] for key in (
    "run_state", "last_checked_utc", "tests_passed", "tests_failed", "tests_required", "active_test", "error_reports"
)}, indent=2))
