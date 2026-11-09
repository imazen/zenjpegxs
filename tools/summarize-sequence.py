#!/usr/bin/env python3
"""Seal an entire balanced changing-video cohort without selecting favorable launches."""
import argparse
import hashlib
import json
from pathlib import Path
import statistics


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('run', type=Path)
    parser.add_argument('log', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    assert not args.output.exists()
    p = json.loads((args.run / 'progress.json').read_text())
    assert p['stage'] == 'complete' and len(p['completed']) == p['required_runs'] == 9
    result = {k: p[k] for k in ['binary_sha256', 'input_sha256', 'source_files_sha256',
        'rustc', 'cpu_model', 'frames', 'rounds_per_arm', 'threads', 'cpus', 'bpp', 'decode_batch',
        'started_utc', 'last_check_utc', 'commands']}
    result.update(scope='Native 1080p YUV422 first 60 public touchdown frames, replayed in persistent packet pipelines; preloaded complete frame input. No capture/network/display timing.',
        input_url='https://media.xiph.org/video/derf/y4m/touchdown_pass_1080p.y4m',
        source_fps='30000/1001', paced_fps=60, run_directory=str(args.run),
        progress_sha256=sha(args.run / 'progress.json'),
        source_snapshot_sha256=sha(args.run / 'source-snapshot.tar.gz'), runs=[])
    for completed in p['completed']:
        log = args.run / (completed['name'] + '.log')
        assert sha(log) == completed['sha256']
        rows = [json.loads(s) for s in log.read_text().splitlines() if s.startswith('{')]
        groups = []
        for arm in sorted({r['arm'] for r in rows}):
            samples = [r for r in rows if r['arm'] == arm]
            assert sorted(r['round'] for r in samples) == list(range(p['rounds_per_arm']))
            metric = lambda key: [r[key] for r in samples if r[key] is not None]
            groups.append(dict(arm=arm, rounds=len(samples), pacing_ns=samples[0]['pacing_ns'],
                final_rows_median_ns=statistics.median(metric('final_rows_ns')),
                final_rows_max_ns=max(metric('final_rows_ns')),
                first_rows_median_ns=statistics.median(metric('first_rows_ns')) if metric('first_rows_ns') else None,
                deadline_misses=sum(r['deadline_lateness_ns'] > 0 for r in samples),
                deadline_lateness_max_ns=max(metric('deadline_lateness_ns'))))
        resource = [s for s in log.read_text().splitlines() if s.startswith('run-heavy: done')]
        assert len(resource) == 1 and 'rc=0 ' in resource[0]
        result['runs'].append(dict(name=completed['name'], sha256=sha(log), resources=resource[0], groups=groups))
    resource = [s for s in args.log.read_text().splitlines() if s.startswith('run-heavy: done')]
    assert len(resource) == 1 and 'rc=0 ' in resource[0]
    result.update(resources=resource[0], raw_wrapper_log_sha256=sha(args.log))
    args.output.write_text(json.dumps(result, indent=2) + '\n')
    assert args.output.stat().st_size < 30000


if __name__ == '__main__':
    main()
