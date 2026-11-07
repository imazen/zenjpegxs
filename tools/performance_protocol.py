"""Exact arm membership for the frozen legacy and reusable-output protocols."""
import json

LEGACY = {"encode": {"C/reuse-output", "C/owned-output", "Rust/owned-output"},
          "decode": {"C/reuse-output", "Rust/reuse-output"}}


def arms(reuse):
    result = {group: names.copy() for group, names in LEGACY.items()}
    if reuse:
        result["encode"].add("Rust/reuse-output")
    if reuse == "only":
        result["encode"].remove("Rust/owned-output")
    return result


def read_protocol(run):
    path = run / "protocol.json"
    if not path.exists():
        return False
    record = json.loads(path.read_text())
    if record == {"version": 7, "reusable_rust_encode_only": True}:
        return "only"
    assert record == {"version": 6, "reusable_rust_encode": True}, record
    return True


def verify(result, reuse):
    expected = arms(reuse)
    groups = result["comparisons"]
    assert len(groups) == len(expected)
    assert {g["group_name"] for g in groups} == set(expected)
    for group in groups:
        names = expected[group["group_name"]]
        assert len(group["benchmarks"]) == len(names)
        assert {b["name"] for b in group["benchmarks"]} == names
        assert group["completed_rounds"] == 30
        assert all(b["summary"]["n"] == 30 for b in group["benchmarks"])
    assert not result["unreliable"] and not result["incomplete"]
