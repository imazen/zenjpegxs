#!/usr/bin/env python3
"""Summarize raw streaming_latency JSONL without merging timing cohorts."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import statistics


def summarize(path):
    raw = path.read_bytes()
    rows = [json.loads(line) for line in raw.splitlines() if line.startswith(b'{')]
    groups = {}
    for row in rows:
        key = (row.get('stage', 'encode'), row['arm'], row.get('pacing_ns', 0))
        groups.setdefault(key, []).append(row)
    out = []
    for (stage, arm, pacing), samples in sorted(groups.items()):
        assert len({r['round'] for r in samples}) == len(samples), 'duplicate rounds'
        metrics = {}
        for key in sorted(samples[0]):
            if key.endswith('_ns') and key != 'pacing_ns':
                values = sorted(r[key] for r in samples if r[key] is not None)
                metrics[key] = None if not values else {
                    'median': statistics.median(values),
                    'p95_nearest_rank': values[math.ceil(len(values)*.95)-1],
                    'p99_nearest_rank': values[math.ceil(len(values)*.99)-1],
                }
        out.append(dict(stage=stage, arm=arm, pacing_ns=pacing,
                        rounds=len(samples), metrics_ns=metrics))
    receipts = [s for s in raw.decode().splitlines() if s.startswith('run-heavy: done')]
    assert len(receipts) == 1 and 'rc=0 ' in receipts[0], 'incomplete or failed run'
    return dict(file=path.name, sha256=hashlib.sha256(raw).hexdigest(),
                resources=receipts[0], groups=out)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('logs', nargs='+', type=Path)
    args = parser.parse_args()
    print(json.dumps(dict(scope='warm repeated RGB8 pilot; no video deadline claim',
                          runs=[summarize(p) for p in args.logs]), indent=2))
