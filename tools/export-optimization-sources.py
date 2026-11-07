#!/usr/bin/env python3
"""Preserve immutable source archives for landed and explicitly named snapshots."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

p = argparse.ArgumentParser()
p.add_argument('first', help='First landed source snapshot to retain')
p.add_argument('output', type=Path)
p.add_argument('--extra', action='append', default=[], help='Additional measured or candidate source snapshot')
a = p.parse_args()
assert not a.output.exists(), 'Preserve previous source exports'
a.output.mkdir(parents=True)

def resolve(revision):
    return subprocess.check_output(['git', 'rev-parse', '--verify', revision + '^{commit}'], text=True).strip()

first = resolve(a.first)
head = resolve('main')
commits = subprocess.check_output(['git', 'rev-list', '--reverse', first + '^..' + head], text=True).splitlines()
commits += [resolve(revision) for revision in a.extra]
commits = list(dict.fromkeys(commits))
records = []
for i, sha in enumerate(commits):
    path = a.output / f'{sha}.tar'
    subprocess.run(['git', 'archive', sha, '-o', str(path.resolve())], check=True)
    records.append(dict(commit=sha, archive=path.name, sha256=hashlib.sha256(path.read_bytes()).hexdigest()))
    (a.output / 'progress.json').write_text(json.dumps(dict(stage='running', completed=i + 1,
        required=len(commits), pid=os.getpid(), commit=sha)) + '\n')
    print(f'{i + 1}/{len(commits)} {sha}', flush=True)
(a.output / 'SOURCES.json').write_text(json.dumps(dict(first=first, head=head, snapshots=records), indent=2) + '\n')
(a.output / 'progress.json').write_text(json.dumps(dict(stage='complete', completed=len(commits),
    required=len(commits), pid=os.getpid())) + '\n')
