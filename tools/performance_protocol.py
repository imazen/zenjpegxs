"""Exact arm membership for the frozen legacy and reusable-output protocols."""
import json

LEGACY = {"encode": {"C/reuse-output", "C/owned-output", "Rust/owned-output"},
          "decode": {"C/reuse-output", "Rust/reuse-output"}}


def arms(reuse):
    return {group: names | ({"Rust/reuse-output"} if reuse and group == "encode" else set())
            for group, names in LEGACY.items()}


def read_protocol(run):
    path = run / "protocol.json"
    if not path.exists():
        return False
    record = json.loads(path.read_text())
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
