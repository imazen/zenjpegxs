#!/usr/bin/env python3
"""Build both decoder versions in one owned source-only staging directory."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import time

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('root', type=Path)
p.add_argument('before', type=Path)
p.add_argument('before_revision')
p.add_argument('after', type=Path)
p.add_argument('after_revision')
p.add_argument('output', type=Path)
a = p.parse_args()
root, output = a.root.resolve(), a.output.resolve()
assert not (root / '.git').exists() and not (root / '.jj').exists(), 'Use an owned source-only copy'
assert not output.exists() and not output.is_relative_to(root / 'rust')
assert not os.environ.get('RUSTFLAGS') and not os.environ.get('CARGO_ENCODED_RUSTFLAGS')

def sources(archive, revision):
    with archive.open('rb') as f:
        assert subprocess.check_output(['git', 'get-tar-commit-id'], stdin=f, text=True).strip() == revision
    with tarfile.open(archive) as t:
        return {m.name: t.extractfile(m).read() for m in t.getmembers()
                if m.isfile() and m.name.startswith('rust/')}

before, after = sources(a.before, a.before_revision), sources(a.after, a.after_revision)
assert before.keys() == after.keys()
changed = [n for n in after if before[n] != after[n]]
assert set(changed) == {'rust/crates/zenjpegxs/src/kernels.rs', 'rust/crates/zenjpegxs/src/unpack.rs'}
for name, content in after.items():
    assert (root / name).read_bytes() == content, f'Unexpected staging edit: {name}'
output.mkdir(parents=True)
env = dict(os.environ, TMPDIR=str(Path.home() / 'tmp'))

def progress(stage, completed, **extra):
    q = output / 'progress.part'
    q.write_text(json.dumps(dict(stage=stage, completed=completed, required=2,
        pid=os.getpid(), updated=time.time(), **extra)) + '\n')
    q.replace(output / 'progress.json')

def archives():
    files = sorted((root / 'rust/target/release/build').glob('zenjpegxs-cref-*/out/lib/*.a'))
    assert files
    return {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest() for p in files}

def restore():
    for name in changed:
        current = (root / name).read_bytes()
        assert current in (before[name], after[name]), f'Concurrent edit; preserve it: {name}'
        if current != after[name]:
            (root / name).write_bytes(after[name])

def build(label, revision, archive):
    subprocess.run(['just', 'profile-build', '', 'line-tables-only',
        str(output / (label + '-build.log'))], cwd=root, env=env, check=True)
    subprocess.run([sys.executable, str(root / 'tools/stage-performance.py'),
        str(root / 'rust/target/release/examples/performance'), str(output), label,
        revision, '--source-archive', str(archive.resolve())], cwd=root, env=env, check=True)

completed = 0
try:
    c_before = archives()
    progress('running', 0, activity='before-build')
    try:
        for name in changed:
            (root / name).write_bytes(before[name])
        build('performance-before-samepath', a.before_revision, a.before)
    finally:
        restore()
    completed = 1
    progress('running', completed, activity='after-build')
    build('performance-final', a.after_revision, a.after)
    completed = 2
    c_after = archives()
    assert c_before == c_after, 'C archives changed between builds'
    (output / 'summary.json').write_text(json.dumps(dict(root=str(root),
        before=a.before_revision, after=a.after_revision, changed=changed,
        c_archives=c_after), indent=2) + '\n')
    progress('complete', completed)
except BaseException as error:
    progress('failed', completed, error=repr(error))
    raise
