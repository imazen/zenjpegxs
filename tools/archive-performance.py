#!/usr/bin/env python3
"""Hash immutable inputs, binaries, raw run data, analyses and root metadata/logs."""
import argparse, hashlib, pathlib
p=argparse.ArgumentParser();p.add_argument('run',type=pathlib.Path);a=p.parse_args();root=a.run.parent
out=root/'SHA256SUMS';assert not out.exists(),'Preserve the existing manifest'
files=set()
for directory in [a.run,root/'inputs',root/'sources',root/'binaries',root/'final-analysis']:
 assert directory.is_dir(),str(directory)
 files.update(p for p in directory.rglob('*') if p.is_file())
files.update(root.glob('*.json'));files.update(root.glob('*.log'))
total=0;temporary=out.with_name(out.name+'.part')
with temporary.open('x') as f:
 for path in sorted(files):
  h=hashlib.sha256()
  with path.open('rb') as source:
   for chunk in iter(lambda:source.read(1024*1024),b''):h.update(chunk);total+=len(chunk)
  f.write(f'{h.hexdigest()}  {path.relative_to(root)}\n')
temporary.rename(out)
print(f'files={len(files)} bytes={total} manifest_sha256={hashlib.sha256(out.read_bytes()).hexdigest()}')
