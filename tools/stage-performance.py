#!/usr/bin/env python3
"""Preserve a measured executable and its exact source snapshot outside git."""
import argparse
import hashlib
import json
import pathlib
import shutil
import subprocess

p = argparse.ArgumentParser()
p.add_argument('binary', type=pathlib.Path)
p.add_argument('directory', type=pathlib.Path)
p.add_argument('name')
p.add_argument('source')
p.add_argument('--features', default='')
a = p.parse_args()
assert len(a.source) == 40 and all(c in '0123456789abcdef' for c in a.source)
a.directory.mkdir(parents=True, exist_ok=True)
paths = [a.directory / (a.name + suffix) for suffix in ['', '.source.tar', '.json']]
assert not any(path.exists() for path in paths), 'Preserve existing staged artifacts'
shutil.copy2(a.binary, paths[0])
subprocess.run(['git', 'archive', a.source, '-o', str(paths[1].resolve())], check=True)
metadata = {
    'source_commit': a.source,
    'features': a.features,
    'original_binary': str(a.binary.resolve()),
    'rustc': subprocess.check_output(['rustc', '-Vv'], text=True),
    'files': {path.name: hashlib.sha256(path.read_bytes()).hexdigest() for path in paths[:2]},
}
paths[2].write_text(json.dumps(metadata, indent=2) + '\n')
print(json.dumps(metadata, indent=2))
