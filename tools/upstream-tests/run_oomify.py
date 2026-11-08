#!/usr/bin/env python3
"""Run the unchanged upstream allocation-failure assertions on C and Rust apps.

Use run-heavy on an eligible Linux host. Only fixture cleanup is disabled so
failed encodes, generated inputs and logs remain available for diagnosis.
"""
import argparse
import datetime
import hashlib
import json
import os
import shutil
from pathlib import Path
import subprocess
import tarfile
import urllib.request


REVISION = "a1cdde8aab003b4f720cda6bee6b4290fde8b49b"
ROOT = Path(__file__).resolve().parents[2]


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build", type=Path, help="Completed --apps build directory")
    parser.add_argument("output", type=Path)
    parser.add_argument("--backend", choices=("c", "rust"), action="append")
    args = parser.parse_args()
    build = args.build.resolve()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    record = dict(stage="prepare", pid=os.getpid(), oomify_revision=REVISION, commands=[], results={})

    def save():
        record["last_check_utc"] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        (output / "progress.json").write_text(json.dumps(record, indent=2) + "\n")

    def run(command, label, cwd=output, env=None):
        record.update(stage=label, current_command=command)
        record["commands"].append(command)
        with (output / (label + ".log")).open("x") as log:
            child = subprocess.Popen(command, cwd=cwd, env=env, stdout=log, stderr=subprocess.STDOUT)
            record["current_pid"] = child.pid
            save()
            while True:
                try:
                    code = child.wait(timeout=20)
                    break
                except subprocess.TimeoutExpired:
                    save()
        record["results"][label] = code
        save()
        return code

    save()
    archive = output / "oomify-source.tar.gz"
    url = f"https://codeload.github.com/tavianator/oomify/tar.gz/{REVISION}"
    with urllib.request.urlopen(url, timeout=60) as response, archive.open("xb") as target:
        while block := response.read(1024 * 1024):
            target.write(block)
    record.update(source_url=url, archive_sha256=sha(archive))
    with tarfile.open(archive) as source:
        source.extractall(output, filter="data")
    source = output / ("oomify-" + REVISION)
    if run(["make", "-j", "4"], "build-tool", source):
        raise SystemExit("OOMify build failed; see build-tool.log")
    original = ROOT / "reference/SVT-JPEG-XS/tests/scripts/OomifyTest.sh"
    script = original.read_text()
    cleanup = 'trap \'rm -rf "$TMP_DIR"\' EXIT'
    if script.count(cleanup) != 1:
        raise ValueError("Upstream cleanup changed; review before preserving its fixtures")
    retained = output / "OomifyTest.sh"
    retained.write_text(script.replace(cleanup, "# Retain every fixture for diagnosis."))
    record["upstream_script_sha256"] = sha(original)
    record["retained_script_sha256"] = sha(retained)
    record["binary_sha256"] = {}
    for backend in args.backend or ("c", "rust"):
        directory = output / backend
        directory.mkdir()
        scratch = directory / "scratch"
        scratch.mkdir()
        for name, suffix in (("SvtJpegxsEncApp", "CControl"), ("SvtJpegxsDecApp", "CControl")):
            binary = build / (name + suffix) if backend == "c" else build / "bin" / name
            shutil.copy2(binary, directory / name)
            record["binary_sha256"][backend + "/" + name] = sha(binary)
        for library in (build / "bin").glob("*.so*"):
            shutil.copy2(library.resolve(), directory / library.name)
        env = os.environ.copy()
        env.update(TMPDIR=str(scratch), XS_RUST_DISPATCH="native")
        # The source script changes LD_LIBRARY_PATH and runs its exact original
        # seven encoder/decoder configurations and allocation-index loops.
        run(["bash", str(retained), str(directory), str(source)], backend, directory, env)
    record["stage"] = "complete" if all(code == 0 for code in record["results"].values()) else "failed"
    save()
    if record["stage"] != "complete":
        raise SystemExit(1)


if __name__ == "__main__":
    main()
