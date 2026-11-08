#!/usr/bin/env python3
"""Build the test-only Rust ABI, then run upstream fixtures with Rust candidates.

Run under run-heavy on an eligible, idle host. The reference tree is read-only;
CMake builds an overlay outside it. A fresh output directory preserves evidence.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import xml.etree.ElementTree as ET


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--features", default="")
    parser.add_argument("--filter", default="*Rust*")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--source-revision", default="source-only; see source_files_sha256")
    parser.add_argument("--memcheck", action="store_true", help="Also run the selected tests under Valgrind")
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    reference = root / "reference/SVT-JPEG-XS"
    manifest = {}
    for pattern in ("rust/crates/zenjpegxs/src/**/*.rs", "rust/crates/zenjpegxs-test-ffi/**/*", "tools/upstream-tests/*",
                    "rust/Cargo.toml", "rust/Cargo.lock", "rust/crates/zenjpegxs/Cargo.toml", "tools/run-upstream-tests.py"):
        for p in sorted(root.glob(pattern)):
            if p.is_file():
                manifest[str(p.relative_to(root))] = hashlib.sha256(p.read_bytes()).hexdigest()
    meta = {"source_files_sha256": manifest, "source_revision": args.source_revision,
            "reference_revision": "01bc7cc7123d2e4a3e330632fabec873f3cee62b",
            "pid": os.getpid(), "started_utc": datetime.now(timezone.utc).isoformat(),
            "features": args.features, "filter": args.filter,
            "host": os.uname().nodename, "commands": [], "stage": "build"}

    def save():
        meta["last_check_utc"] = datetime.now(timezone.utc).isoformat()
        (output / "progress.json").write_text(json.dumps(meta, indent=2) + "\n")

    def fail(message):
        meta.update(stage="failed", failure=message)
        save()
        raise SystemExit(message)

    def run(command, name, cwd=root):
        meta["commands"].append(command)
        save()
        with (output / (name + ".log")).open("w") as log:
            result = subprocess.run(command, cwd=cwd, stdout=log, stderr=subprocess.STDOUT)
        if result.returncode:
            meta.update(stage="failed", failed_command=name, exit_code=result.returncode)
            save()
            raise SystemExit(f"{name} failed ({result.returncode}): {output / (name + '.log')}")

    cargo = ["cargo", "build", "--locked", "--release", "-p", "zenjpegxs-test-ffi"]
    if args.features:
        cargo += ["--features", args.features]
    run(cargo, "rust-build", root / "rust")
    for name, expected in manifest.items():
        if hashlib.sha256((root / name).read_bytes()).hexdigest() != expected:
            fail(f"Source changed during Rust build: {name}")
    library = root / "rust/target/release/libzenjpegxs_test_ffi.a"
    run(["cmake", "-S", str(root / "tools/upstream-tests"), "-B", str(output / "build"),
         "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release", f"-DXS_REFERENCE={reference}",
         f"-DXS_RUST_LIBRARY={library}"], "configure")
    run(["cmake", "--build", str(output / "build"), "--target", "SvtJpegxsUnitTests", "--parallel", str(args.jobs)], "cxx-build")
    matches = list((output / "build").rglob("SvtJpegxsUnitTests"))
    binaries = [p for p in matches if p.is_file() and os.access(p, os.X_OK)]
    if len(binaries) != 1:
        fail(f"Expected one test binary, found {binaries}")
    binary = binaries[0]
    meta.update(stage="test", binary=str(binary), binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                library_sha256=hashlib.sha256(library.read_bytes()).hexdigest())
    run([str(binary), f"--gtest_filter={args.filter}", f"--gtest_output=xml:{output / 'results.xml'}"], "tests")
    suites = ET.parse(output / "results.xml").getroot()
    cases = list(suites.iter("testcase"))
    rust_cases = [c for c in cases if "Rust" in c.get("name", "")]
    executed = [c for c in rust_cases if c.get("status") == "run" and c.find("skipped") is None]
    if not executed:
        fail("No Rust candidate tests executed")
    if args.memcheck:
        meta["stage"] = "memcheck"
        run(["valgrind", "--error-exitcode=99", "--track-origins=yes", "--leak-check=full",
             "--show-leak-kinds=all", "--errors-for-leak-kinds=definite,indirect", "--error-limit=no",
             f"--log-file={output / 'memcheck.log'}", str(binary), f"--gtest_filter={args.filter}",
             f"--gtest_output=xml:{output / 'memcheck.xml'}"], "memcheck-tests")
        checked = [c for c in ET.parse(output / "memcheck.xml").getroot().iter("testcase")
                   if "Rust" in c.get("name", "") and c.get("status") == "run" and c.find("skipped") is None]
        if len(checked) != len(executed):
            fail(f"Memcheck executed {len(checked)} Rust cases; expected {len(executed)}")
        meta["memcheck_rust_executed"] = len(checked)
    meta.update(stage="complete", total_cases=len(cases),
                executed_cases=sum(c.get("status") == "run" and c.find("skipped") is None for c in cases),
                skipped_cases=sum(c.find("skipped") is not None for c in cases),
                disabled_cases=sum(c.get("status") == "notrun" for c in cases),
                rust_cases=len(rust_cases), rust_executed=len(executed),
                rust_failures=sum(c.find("failure") is not None for c in rust_cases),
                rust_skips=sum(c.find("skipped") is not None for c in rust_cases),
                rust_tests=[f"{c.get('classname')}.{c.get('name')}" for c in rust_cases])
    save()
    print(json.dumps({k: v for k, v in meta.items() if k not in ("source_files_sha256", "commands")}, indent=2))


if __name__ == "__main__":
    main()
