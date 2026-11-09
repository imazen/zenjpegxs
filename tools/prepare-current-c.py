#!/usr/bin/env python3
"""Freeze and verify a separate current-C performance control; never moves the oracle pin."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile

UPSTREAM = '2dc3564845f7d4377dc550b9b9bba199960d8683'
PROFILE_FIX = '2c479dd3314206410940f1cfaf64a97f50b4d72c'


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(exist_ok=False, parents=True)
    root = Path(__file__).resolve().parents[1]
    meta = dict(stage='fetch', pid=os.getpid(), upstream_revision=UPSTREAM,
                profile_fix_revision=PROFILE_FIX, commands=[])
    def save():
        meta['last_check_utc'] = datetime.now(timezone.utc).isoformat()
        (output/'progress.json').write_text(json.dumps(meta,indent=2)+'\n')
    def run(name, command, cwd=root):
        meta.update(stage=name)
        meta['commands'].append([str(x) for x in command])
        save()
        with (output/(name+'.log')).open('xb') as log:
            result = subprocess.run([str(x) for x in command],cwd=cwd,stdout=log,stderr=subprocess.STDOUT)
        if result.returncode:
            meta.update(stage='failed', failed_command=name, exit_code=result.returncode)
            save()
            raise SystemExit(result.returncode)
    save()
    with (output/'source.tar.gz').open('xb') as archive:
        subprocess.run(['gh','api',f'repos/OpenVisualCloud/SVT-JPEG-XS/tarball/{UPSTREAM}'],stdout=archive,check=True)
    tree = subprocess.check_output(['gh','api',f'repos/OpenVisualCloud/SVT-JPEG-XS/git/trees/{UPSTREAM}?recursive=1'])
    (output/'tree.json').write_bytes(tree)
    with tarfile.open(output/'source.tar.gz') as archive:
        archive.extractall(output/'unpacked',filter='data')
    sources = list((output/'unpacked').iterdir())
    assert len(sources)==1 and sources[0].is_dir()
    sources[0].rename(output/'source')
    run('verify-source',['python3',root/'tools/verify-reference.py','--reference',output/'source',
        '--revision',UPSTREAM,'--tree-json',output/'tree.json','--write-lock-candidate',output/'source.lock.json'])
    raw = subprocess.check_output(['gh','api',f'repos/lilith/SVT-JPEG-XS/commits/{PROFILE_FIX}'])
    (output/'profile-fix.json').write_bytes(raw)
    files = [f for f in json.loads(raw)['files'] if f['filename'].startswith('Source/')]
    assert len(files)==4
    patch = ''.join(f"--- a/{f['filename']}\n+++ b/{f['filename']}\n{f['patch']}\n" for f in files)
    (output/'auto-profile.patch').write_text(patch)
    # Validate the complete ordered correction chain on a copy before compiling.
    shutil.copytree(output/'source',output/'patch-probe')
    patches = sorted((root/'reference/patches').glob('*.patch'))
    assert len(patches)==3
    for index, path in enumerate(patches):
        run(f'probe-included-sd-{index}',['patch','--batch','--dry-run','--reverse','--fuzz=0','-p1','-i',path],output/'source')
    run('probe-profile-fix',['patch','--batch','--forward','--fuzz=0','-p1','-i',output/'auto-profile.patch'],output/'patch-probe')
    meta.update(stage='ready', blob_count=len(json.loads((output/'source.lock.json').read_text())['blob_sha1']),
                files_sha256={name:hashlib.sha256((output/name).read_bytes()).hexdigest()
                              for name in ['source.tar.gz','tree.json','source.lock.json','profile-fix.json','auto-profile.patch']})
    save()
    print(json.dumps(meta,indent=2))


if __name__=='__main__':
    main()
