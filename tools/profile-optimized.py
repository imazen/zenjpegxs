#!/usr/bin/env python3
"""Run current C/Rust CPU, queue-pressure and memory controls sequentially."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

p = argparse.ArgumentParser()
p.add_argument('binary', type=Path)
p.add_argument('baseline', type=Path)
p.add_argument('output', type=Path)
a = p.parse_args()
a.output.mkdir()
queued = []
for arm in ['rust-encode-reused', 'c-encode', 'rust-decode', 'c-decode']:
    for tool, frames, tag in [('stat', 300, 'cycles'), ('stat', 300, 'queues'),
                              ('cpu', 1000, 'cpu'), ('memory', 1000, 'memory')]:
        queued.append((arm, tool, frames, tag))
meta = dict(binary_sha256=hashlib.sha256(a.binary.read_bytes()).hexdigest(),
            started=time.time(), pid=os.getpid(), jobs=queued)
(a.output / 'host.json').write_text(json.dumps(meta, indent=2) + '\n')

def progress(stage, completed, **extra):
    path = a.output / 'progress.json'
    temporary = path.with_suffix('.part')
    temporary.write_text(json.dumps(dict(stage=stage, completed=completed,
        required=len(queued), pid=os.getpid(), updated=time.time(), **extra)) + '\n')
    temporary.replace(path)

for i, (arm, tool, frames, tag) in enumerate(queued):
    progress('running', i, arm=arm, tool=tool, tag=tag)
    command = [sys.executable, str(Path(__file__).with_name('profile-performance.py')),
               str(a.binary), str(a.baseline), str(a.output), '--arm', arm,
               '--tool', tool, '--frames', str(frames), '--tag', tag]
    if tag == 'queues':
        command += ['--events', '{cycles:u,de_dis_dispatch_token_stalls1.load_queue_rsrc_stall:u,de_dis_dispatch_token_stalls1.store_queue_rsrc_stall:u,ic_fetch_stall.ic_stall_any:u,de_dis_uop_queue_empty_di0:u}']
    print(f'{i + 1}/{len(queued)} {arm} {tag}', flush=True)
    result = subprocess.run(command)
    if result.returncode:
        progress('failed', i, returncode=result.returncode, command=command)
        raise SystemExit(result.returncode)
progress('complete', len(queued))
