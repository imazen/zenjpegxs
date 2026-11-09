#!/usr/bin/env python3
"""Collect only complete, parity-verified profiler counter windows."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import platform


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    p = argparse.ArgumentParser(__doc__)
    p.add_argument('directory', type=Path)
    p.add_argument('output', type=Path)
    p.add_argument('--match', default='*-stat-*')
    p.add_argument('--scope', required=True)
    p.add_argument('--resource-log', action='append', type=Path, default=[])
    a = p.parse_args()
    directories = sorted(a.directory.glob(a.match))
    assert directories, a.match
    result = dict(host=platform.node(), observed_utc=datetime.now(timezone.utc).isoformat(),
                  scope=a.scope, cases={}, resources={})
    for d in directories:
        state = json.loads((d/'progress.json').read_text())
        assert state['stage'] == 'complete', d
        meta = json.loads((d/'command.json').read_text())
        outcome = json.loads((d/'result.json').read_text())
        assert outcome['parity_verified'] and outcome['profiled_frames'] == meta['frames']
        values = {}
        for line in (d/'counters.tsv').read_text().splitlines():
            if line and not line.startswith('#'):
                fields = line.split('\t')
                assert '<not' not in fields[0], line
                value = float(fields[0]) if '.' in fields[0] else int(fields[0])
                values[fields[2]] = dict(value=value, unit=fields[1], running_pct=float(fields[4]))
                assert float(fields[4]) >= 99.9, line
        assert values
        result['cases'][d.name] = dict(frames=meta['frames'], arm=meta['arm'], counters=values,
            binary_sha256=meta['binary_sha256'], stream_sha256=meta['stream_sha256'],
            counters_sha256=sha(d/'counters.tsv'), command_sha256=sha(d/'command.json'),
            result_sha256=sha(d/'result.json'), artifact_directory=str(d.resolve()))
    for path in a.resource_log:
        lines=path.read_text().splitlines()
        summaries=[s for s in lines if s.startswith('run-heavy: done') or 'test result:' in s]
        assert summaries, path
        result['resources'][path.name] = dict(sha256=sha(path), summaries=summaries)
    a.output.write_text(json.dumps(result,indent=2)+'\n')


if __name__ == '__main__':
    main()
