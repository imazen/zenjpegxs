#!/usr/bin/env python3
"""Hash a completed optimization archive, refusing changing or missing artifacts."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument('directory', type=Path)
p.add_argument('--complete', action='append', required=True, help='Required completed progress file, relative to archive')
a = p.parse_args()
root = a.directory.resolve()
manifest = root / 'SHA256SUMS'
partial = root / 'SHA256SUMS.part'
index = root / 'ARCHIVE.json'
progress = root / 'ARCHIVE-PROGRESS.json'
progress_partial = root / 'ARCHIVE-PROGRESS.json.part'
excluded = {manifest, partial, index, progress, progress_partial}
assert root.is_dir() and not any(path.exists() for path in excluded), 'Preserve earlier archive metadata'
gates = {}
for name in a.complete:
    path = (root / name).resolve()
    assert path.is_relative_to(root)
    gate = json.loads(path.read_text())
    assert gate['stage'] == 'complete' and gate['completed'] == gate['required'], (name, gate)
    gates[name] = gate

def files():
    return {path for path in root.rglob('*') if path.is_file() and path not in excluded}

def save(stage, count, total_bytes, **extra):
    progress_partial.write_text(json.dumps(dict(stage=stage, completed=count, required=len(selected),
        bytes=total_bytes, updated=datetime.now(timezone.utc).isoformat(), **extra)) + '\n')
    progress_partial.replace(progress)

selected = files()
total = 0
count = 0
save('running', count, total)
try:
    with partial.open('x') as output:
        for path in sorted(selected):
            before = path.stat()
            digest = hashlib.sha256()
            with path.open('rb') as source:
                for block in iter(lambda: source.read(1024 * 1024), b''):
                    digest.update(block)
                    total += len(block)
            after = path.stat()
            assert (before.st_size, before.st_mtime_ns) == (after.st_size, after.st_mtime_ns), path
            output.write(f'{digest.hexdigest()}  {path.relative_to(root)}\n')
            count += 1
            if count % 1000 == 0:
                save('running', count, total)
                print(f'{count}/{len(selected)} files, {total} bytes', flush=True)
    assert selected == files(), 'Archive file membership changed while hashing'
    partial.rename(manifest)
    record = dict(files=count, bytes=total, manifest_sha256=hashlib.sha256(manifest.read_bytes()).hexdigest(),
        completed=datetime.now(timezone.utc).isoformat(), gates=gates,
        exclusions=sorted(path.name for path in excluded))
    index.write_text(json.dumps(record, indent=2) + '\n')
    save('complete', count, total)
    print(json.dumps(record, indent=2))
except BaseException as error:
    save('failed', count, total, error=repr(error))
    raise
