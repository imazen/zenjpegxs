#!/usr/bin/env python3
"""Audit all stored Git objects, including unreachable history, without deleting any.

Requires downloaded gitleaks and git-sizer executables and an external ripgrep
pattern file. Reports, extracted objects and potentially sensitive matches stay
in an explicitly selected directory outside the checkout. No scan result is a
proof that every possible secret or personal identifier has been recognized.
"""
import argparse
import collections
import json
import os
from pathlib import Path
import subprocess


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('output', type=Path)
    ap.add_argument('--gitleaks', required=True, type=Path)
    ap.add_argument('--git-sizer', required=True, type=Path)
    ap.add_argument('--patterns', required=True, type=Path)
    args = ap.parse_args()
    root = Path(subprocess.check_output(['git', 'rev-parse', '--show-toplevel'], text=True).strip())
    out = args.output.resolve()
    if out.is_relative_to(root):
        ap.error('output must be outside the checkout')
    out.mkdir(mode=0o700, parents=True, exist_ok=False)
    os.chmod(out, 0o700)
    objects = out / 'objects'
    objects.mkdir()
    rows = subprocess.check_output(['git', 'cat-file', '--batch-all-objects',
                                   '--batch-check=%(objectname) %(objecttype) %(objectsize)'], text=True).splitlines()
    inventory = [{'oid': a, 'type': b, 'bytes': int(c)} for a, b, c in (r.split() for r in rows)]
    (out / 'inventory.json').write_text(json.dumps(inventory, indent=2) + '\n')
    paths = {}
    for line in subprocess.check_output(['git', 'rev-list', '--objects', '--all', '--reflog'], text=True).splitlines():
        oid, _, path = line.partition(' ')
        if path:
            paths[oid] = path
    batch = subprocess.Popen(['git', 'cat-file', '--batch'], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    try:
        for obj in inventory:
            # Commit/tag messages and authors also need scanning. Trees encode names.
            batch.stdin.write((obj['oid'] + '\n').encode())
            batch.stdin.flush()
            header = batch.stdout.readline().decode().split()
            assert header[0] == obj['oid'] and int(header[2]) == obj['bytes']
            data = batch.stdout.read(obj['bytes'])
            assert len(data) == obj['bytes'] and batch.stdout.read(1) == b'\n'
            (objects / (obj['oid'] + '.' + obj['type'])).write_bytes(data)
    finally:
        batch.stdin.close()
        assert batch.wait() == 0
    status = {}

    def run(name, command, allowed=(0,)):
        with (out / (name + '.log')).open('wb') as log:
            rc = subprocess.run([str(x) for x in command], stdout=log, stderr=subprocess.STDOUT).returncode
        status[name] = rc
        if rc not in allowed:
            raise RuntimeError(f'{name} failed with exit {rc}; inspect its private log')

    common = ['--redact=100', '--no-banner', '--ignore-gitleaks-allow',
              '--gitleaks-ignore-path', out / 'absent-ignore-file',
              '--max-archive-depth', '2', '--report-format', 'json']
    run('git-sizer', [args.git_sizer.resolve(), '--verbose'])
    run('git-credentials', [args.gitleaks.resolve(), 'git', '--log-opts=--all --reflog --full-history',
                           *common, '--report-path', out / 'git-credentials.json', root], (0, 1))
    run('all-object-credentials', [args.gitleaks.resolve(), 'dir', *common,
                                  '--report-path', out / 'all-object-credentials.json', objects], (0, 1))
    # rg's full output can contain personal information; never forward this log.
    run('all-object-patterns', ['rg', '--hidden', '--no-ignore', '--text', '--json', '--ignore-case',
                                '--file', args.patterns.resolve(), objects], (0, 1))
    counts = collections.Counter(o['type'] for o in inventory)
    largest = sorted((dict(o, path=paths.get(o['oid'])) for o in inventory if o['type'] == 'blob'),
                     key=lambda o: o['bytes'], reverse=True)[:20]
    summary = {'object_counts': dict(counts), 'uncompressed_object_bytes': sum(o['bytes'] for o in inventory),
               'largest_blobs': largest, 'command_exit_codes': status}
    for name in ['git-credentials', 'all-object-credentials']:
        report = out / (name + '.json')
        summary[name + '-findings'] = len(json.loads(report.read_text())) if report.exists() else 0
    (out / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n')
    print(json.dumps({'objects': dict(counts), 'exit_codes': status,
                      'credential_findings': {k: v for k, v in summary.items() if k.endswith('-findings')}}, indent=2))


if __name__ == '__main__':
    main()
