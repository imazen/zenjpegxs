#!/usr/bin/env python3
"""Make a small committed receipt while leaving streams, planes and raw logs outside git."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('run', type=Path)
    parser.add_argument('log', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--diagnostic-build', type=Path)
    parser.add_argument('--axis-control-log', type=Path)
    parser.add_argument('--axis-control-binary', type=Path)
    args = parser.parse_args()
    assert not args.output.exists()
    meta = json.loads((args.run / 'progress.json').read_text())
    assert meta['stage'] == 'complete'
    rows = [json.loads(s) for s in (args.run / 'matrix/cases.jsonl').read_text().splitlines()]
    resources = [s for s in args.log.read_text().splitlines() if s.startswith('run-heavy: done')]
    assert len(resources) == 1 and 'rc=0 ' in resources[0]
    summary = {k: meta[k] for k in ['label', 'binary_sha256', 'versions', 'started_utc', 'last_check_utc', 'matrix', 'source_files_sha256']}
    summary.update(scope='Independent-codec compatibility assessment, not a conformance or performance claim.',
                   host_cpu='AMD Ryzen 9 5900XT', resources=resources[0],
                   full_progress_sha256=sha(args.run / 'progress.json'),
                   source_snapshot_sha256=sha(args.run / 'source-snapshot.tar.gz'),
                   raw_log_sha256=sha(args.log), artifact_root=str(args.run))
    assert (args.diagnostic_build is not None) == meta['label'].startswith('private-')
    if args.diagnostic_build:
        build = json.loads((args.diagnostic_build / 'progress.json').read_text())
        assert build['stage'] == 'complete' and build['binary_sha256'] == meta['binary_sha256']
        summary['private_diagnostic_build'] = build
    assert (args.axis_control_log is None) == (args.axis_control_binary is None)
    if args.axis_control_log:
        lines = args.axis_control_log.read_text().splitlines()
        witness = [json.loads(s) for s in lines if s.startswith('{')]
        assert len(witness) == 1 and witness[0]['input'] == witness[0]['normative_inverse']
        assert witness[0]['published_coefficients'] != witness[0]['normative_vertical_then_horizontal_coefficients']
        resource = [s for s in lines if s.startswith('run-heavy: done')]
        assert len(resource) == 1 and 'rc=0 ' in resource[0]
        summary['axis_order_witness'] = dict(result=witness[0], resources=resource[0],
            source_sha256=sha(Path(__file__).parent / 'interop-gate/src/bin/axis_order.rs'),
            binary_sha256=sha(args.axis_control_binary), log_sha256=sha(args.axis_control_log))
    for producer in sorted({r['producer'] for r in rows}):
        selected = [r for r in rows if r['producer'] == producer]
        summary.setdefault('comparisons', {})[producer] = {
            key: dict(Counter(r.get(key, {}).get('status', 'encode_rejection') for r in selected))
            for key in ['zen_svt', 'zen_oxideav', 'svt_oxideav', 'zen_threads']}
    diagnostic = [r for r in rows if r.get('unrestricted_diagnostic')]
    summary['declaration_only_diagnostic'] = dict(
        change='Clear Ppih/Plev in separate copies; payload unchanged. Never counted as original-stream interoperability.',
        outcomes=dict(Counter(r['unrestricted_diagnostic']['zen_oxideav']['status'] for r in diagnostic)),
        changed_original_zen_pixels=sum(r['unrestricted_diagnostic']['zen_original_pixels']['status'] != 'exact' for r in diagnostic),
        disagreement_ids=[r['id'] for r in diagnostic if r['unrestricted_diagnostic']['zen_oxideav']['status'] != 'exact'])
    summary['encoder_rejections'] = [{k: r[k] for k in ['id', 'producer', 'encode_error']} for r in rows if 'encode_error' in r]
    if 'declared_profiles' in meta:
        summary['declared_profiles'] = meta['declared_profiles']
    cameras = meta.get('cameras', [])
    summary['cameras'] = dict(samples=len(cameras),
        ticoraw_frozen_cfa_hashes_passed=len(cameras),
        zen=dict(Counter(c['result']['zen']['status'] for c in cameras)),
        svt=dict(Counter(c['result']['svt']['status'] for c in cameras)),
        oxideav=dict(Counter(c['result']['oxideav']['status'] for c in cameras)),
        controls=[{k: c[k] for k in ['id', 'nef_sha256', 'cfa_sha256']} for c in cameras])
    args.output.write_text(json.dumps(summary, indent=2) + '\n')
    assert args.output.stat().st_size < 30000


if __name__ == '__main__':
    main()
