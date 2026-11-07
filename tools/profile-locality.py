#!/usr/bin/env python3
"""Compare LS dispatch/L2 misses with matched ownership and current C controls."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import time

p = argparse.ArgumentParser()
p.add_argument('before', type=Path)
p.add_argument('after', type=Path)
p.add_argument('baseline', type=Path)
p.add_argument('output', type=Path)
a = p.parse_args()
a.output.mkdir()
jobs = [(a.before, 'rust-encode', 'before-owned'), (a.after, 'rust-encode', 'after-owned'),
        (a.after, 'rust-encode-reused', 'after-reused'), (a.after, 'c-encode', 'current-c'),
        (a.before, 'rust-decode', 'before'), (a.after, 'rust-decode', 'after'),
        (a.after, 'c-decode', 'current-c')]
events = '{cycles:u,ls_dispatch.ld_dispatch:u,ls_dispatch.store_dispatch:u,ls_dispatch.ld_st_dispatch:u,l2_cache_misses_from_dc_misses:u}'

def progress(stage, completed, **extra):
    path = a.output / 'progress.json'
    temporary = path.with_suffix('.part')
    temporary.write_text(json.dumps(dict(stage=stage, completed=completed, required=len(jobs),
        pid=os.getpid(), updated=time.time(), **extra)) + '\n')
    temporary.replace(path)

for i, (binary, arm, tag) in enumerate(jobs):
    command = [sys.executable, str(Path(__file__).with_name('profile-performance.py')),
        str(binary), str(a.baseline), str(a.output), '--tool', 'stat', '--arm', arm,
        '--frames', '300', '--tag', tag, '--events', events]
    progress('running', i, command=command)
    print(f'{i + 1}/{len(jobs)} {arm} {tag}', flush=True)
    result = subprocess.run(command)
    if result.returncode:
        progress('failed', i, returncode=result.returncode)
        raise SystemExit(result.returncode)
progress('complete', len(jobs))
