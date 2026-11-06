#!/usr/bin/env python3
"""Build the pinned upstream causal profiler without CMake git/network fetches."""
import argparse, hashlib, json, os, pathlib, subprocess, tarfile, urllib.request
p = argparse.ArgumentParser()
p.add_argument('source', type=pathlib.Path)
p.add_argument('work', type=pathlib.Path)
p.add_argument('install', type=pathlib.Path)
a = p.parse_args()
a.work.mkdir(parents=True, exist_ok=True)
coz_revision = 'dfc22c6c6f54cfbf085199440089cb29552f67d6'
assert subprocess.check_output(['git', '-C', str(a.source), 'rev-parse', 'HEAD'], text=True).strip() == coz_revision
subprocess.run(['git', '-C', str(a.source), 'diff', '--exit-code', 'HEAD'], check=True)
pins = {'lief': ('lief-project/LIEF', '038b60671f12dbd86bf84d9f8a38395bd2a8176e'), 'libelfin': ('plasma-umass/libelfin', '5a032d5896f98aa57200e6e58e93f1dac0527a90')}
meta = {'coz': {'repository': 'https://github.com/plasma-umass/coz', 'revision': coz_revision}}
dirs = {}
for name, (repo, rev) in pins.items():
    archive = a.work / f'{name}-{rev}.tar.gz'
    destination = a.work / name
    if not archive.exists():
        with urllib.request.urlopen(f'https://codeload.github.com/{repo}/tar.gz/{rev}') as source, archive.open('xb') as target:
            while (chunk := source.read(1024 * 1024)):
                target.write(chunk)
    if not destination.exists():
        destination.mkdir()
        with tarfile.open(archive) as t:
            members = t.getmembers()
            prefix = members[0].name.split('/')[0]
            t.extractall(destination, filter='data')
        (destination / 'source-path.txt').write_text(str(destination / prefix))
    dirs[name] = pathlib.Path((destination / 'source-path.txt').read_text())
    meta[name] = {'repository': f'https://github.com/{repo}', 'revision': rev, 'archive_url': f'https://codeload.github.com/{repo}/tar.gz/{rev}', 'archive_sha256': hashlib.sha256(archive.read_bytes()).hexdigest()}
(a.work / 'source-identity.json').write_text(json.dumps(meta, indent=2) + '\n')
command = ['cmake', '-S', str(a.source), '-B', str(a.work / 'build'), '-DCMAKE_BUILD_TYPE=Release', '-DBUILD_BENCHMARKS=OFF', '-DFETCHCONTENT_FULLY_DISCONNECTED=ON', f"-DFETCHCONTENT_SOURCE_DIR_LIEF={dirs['lief']}", f"-DFETCHCONTENT_SOURCE_DIR_LIBELFIN={dirs['libelfin']}", f'-DCMAKE_INSTALL_PREFIX={a.install}']
subprocess.run(command, check=True)
subprocess.run(['cmake', '--build', str(a.work / 'build'), '--parallel', os.environ.get('CARGO_BUILD_JOBS', '4')], check=True)
subprocess.run(['cmake', '--install', str(a.work / 'build')], check=True)
