#!/usr/bin/env python3
"""Run and retain independent-codec assessments; failures remain explicit in the receipt."""
import argparse
from collections import Counter
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tarfile

ROOT = Path(__file__).resolve().parents[1]


def sha(path):
    h = hashlib.sha256()
    with path.open('rb') as source:
        while block := source.read(1024 * 1024):
            h.update(block)
    return h.hexdigest()


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--cameras', type=Path)
    parser.add_argument('--label', default='published-crates')
    parser.add_argument('--declared-profiles', action='store_true')
    args = parser.parse_args()
    binary = args.binary.resolve()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    files = sorted(set(ROOT.glob('rust/crates/zenjpegxs/src/**/*.rs')) |
                   set(ROOT.glob('tools/interop-gate/src/**/*.rs')) |
                   {ROOT / 'tools/interop-gate/Cargo.toml', ROOT / 'tools/interop-gate/Cargo.lock',
                    ROOT / 'tools/run-interop.py', ROOT / 'tools/fetch-interop-camera.py'})
    source_hashes = {str(p.relative_to(ROOT)): sha(p) for p in files}
    with tarfile.open(out / 'source-snapshot.tar.gz', 'x:gz') as archive:
        for p in files:
            archive.add(p, arcname=str(p.relative_to(ROOT)), recursive=False)
    meta = dict(stage='start', pid=os.getpid(), started_utc=datetime.now(timezone.utc).isoformat(),
                label=args.label, binary_sha256=sha(binary), source_files_sha256=source_hashes,
                versions={'oxideav-jpegxs': '0.0.9', 'ticoraw': '0.2.0'}, commands=[], completed=[])

    def save():
        meta['last_check_utc'] = datetime.now(timezone.utc).isoformat()
        (out / 'progress.json').write_text(json.dumps(meta, indent=2) + '\n')

    def run(name, command):
        meta.update(stage=name, child_command=list(map(str, command)))
        meta['commands'].append(list(map(str, command)))
        save()
        with (out / (name + '.log')).open('xb') as log:
            child = subprocess.Popen(list(map(str, command)), stdout=log, stderr=subprocess.STDOUT)
            meta['child_pid'] = child.pid
            save()
            try:
                rc = child.wait(timeout=600)
            except subprocess.TimeoutExpired:
                child.terminate()
                try:
                    child.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
                raise
        if rc:
            raise RuntimeError(f'{name}: rc={rc}')
        meta['completed'].append(name)
        save()

    try:
        run('matrix', [binary, 'matrix', out / 'matrix'])
        rows = [json.loads(s) for s in (out / 'matrix/cases.jsonl').read_text().splitlines()]
        assert len(rows) == 349, 'missing matrix cells'
        assert len({r['id'] for r in rows}) == 349
        assert 'PANIC' not in json.dumps(rows)
        # Mandatory controls. Cross-implementation disagreements are assessment findings,
        # not silently accepted as proof of conformance or interoperability.
        own = [r for r in rows if r['producer'] == 'zenjpegxs+SVT-byte-control']
        assert len(own) == 133
        assert all(r['zen_svt']['status'] == r['zen_threads']['status'] == 'exact' for r in own)
        for r in rows:
            if r.get('lossless_source'):
                producer = 'oxideav' if r['producer'] == 'oxideav-jpegxs' else 'zen'
                assert r['lossless_source'][producer]['status'] == 'exact', r['id']
        meta['matrix'] = dict(cells=len(rows), encoded=sum('encode_error' not in r for r in rows),
            producer_counts=dict(Counter(r['producer'] for r in rows)),
            zen_oxideav=dict(Counter(r.get('zen_oxideav', {}).get('status', 'encode_rejection') for r in rows)),
            cases_sha256=sha(out / 'matrix/cases.jsonl'))
        if args.declared_profiles:
            run('declared-profiles', [binary, 'declared-profiles', out / 'declared-profiles'])
            cases = out / 'declared-profiles/cases.jsonl'
            declared = [json.loads(s) for s in cases.read_text().splitlines()]
            assert len(declared) == len({r['id'] for r in declared}) == 45
            for r in declared:
                assert all(r[key]['status'] == 'exact' for key in ['zen_svt', 'zen_threads', 'zen_oxideav'])
            meta['declared_profiles'] = dict(scope='Actual EncoderConfig profile/level overrides; unmodified published peer; regular 8bpp, five layouts, depths 8/10/12, V0/V1/V2.',
                configurations=45, exact=45, cases_sha256=sha(cases))
        if args.cameras:
            receipt = json.loads((args.cameras / 'receipt.json').read_text())
            meta['camera_manifest_sha256'] = sha(args.cameras / 'receipt.json')
            meta['cameras'] = []
            for sample in receipt['samples']:
                source = args.cameras / sample['path']
                assert sha(source) == sample['nef_sha256']
                name = sample['id']
                run(name, [binary, 'camera', source, out / name])
                cfa = out / name / 'camera.ticoraw.cfa-u16le'
                assert sha(cfa) == sample['cfa_sha256'], name
                row = json.loads((out / name / 'camera.json').read_text())
                assert [row['ticoraw']['width'], row['ticoraw']['height']] == [sample['width'], sample['height']]
                meta['cameras'].append(dict(id=name, nef_sha256=sample['nef_sha256'], cfa_sha256=sha(cfa), result=row))
        assert all(sha(ROOT / name) == expected for name, expected in source_hashes.items()), 'source changed during assessment'
        assert sha(binary) == meta['binary_sha256']
        meta['artifacts'] = {str(p.relative_to(out)): sha(p) for p in sorted(out.rglob('*')) if p.is_file() and p.name not in ['progress.json', 'source-snapshot.tar.gz']}
        meta['stage'] = 'complete'
    except BaseException as error:
        meta.update(stage='failed', failure=repr(error))
        raise
    finally:
        save()
    print(json.dumps(dict(stage=meta['stage'], matrix=meta['matrix'], cameras=len(meta.get('cameras', []))), indent=2))


if __name__ == '__main__':
    main()
