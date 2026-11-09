#!/usr/bin/env python3
"""Audit actual automatic/legacy SVT byte pairs; no private infrastructure paths."""
import argparse
import collections
import hashlib
import json
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument('streams', type=Path)
p.add_argument('receipt', type=Path)
p.add_argument('--cases', type=Path)
a = p.parse_args()
changed = collections.Counter()
auto = collections.Counter()
count = 0
records = []
for path in sorted(a.streams.glob('*-auto.jxs')):
    before = path.with_name(path.name.replace('-auto.jxs', '-legacy.jxs')).read_bytes()
    after = path.read_bytes()
    assert after[:4] == before[:4] == bytes.fromhex('ff10ff50')
    pos = 4 + int.from_bytes(after[4:6], 'big')
    assert after[pos:pos+2] == bytes.fromhex('ff12')
    ppih = pos+8
    old = int.from_bytes(before[ppih:ppih+2], 'big')
    new = int.from_bytes(after[ppih:ppih+2], 'big')
    assert after[:ppih] == before[:ppih]
    assert after[ppih+2:] == before[ppih+2:]
    records.append({'case':path.name.replace('-auto.jxs',''),
                    'before_ppih':f'{old:04x}','after_ppih':f'{new:04x}',
                    'before_sha256':hashlib.sha256(before).hexdigest(),
                    'after_sha256':hashlib.sha256(after).hexdigest(),
                    'payload_without_ppih_sha256':hashlib.sha256(after[:ppih]+after[ppih+2:]).hexdigest(),
                    'pixels_sha256':hashlib.sha256(path.with_name(path.name.replace('-auto.jxs','-pixels.bin')).read_bytes()).hexdigest()})
    auto[f'{new:04x}'] += 1
    if old != new:
        changed[f'{old:04x}->{new:04x}'] += 1
    count += 1
assert count == 476, count
receipt = {'pairs': count, 'changed_headers': sum(changed.values()),
           'unchanged_headers': count-sum(changed.values()),
           'changed_fields': ['Ppih (two bytes only)'],
           'transitions': dict(sorted(changed.items())),
           'automatic_profiles': dict(sorted(auto.items())),
           'pixel_comparison': 'separate C++ regression compares every active decoded sample',
           'driver_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest()}
if a.cases:
    a.cases.write_text(''.join(json.dumps(row,sort_keys=True)+'\n' for row in records))
    receipt['case_ledger'] = {'name':a.cases.name,'rows':len(records),
                            'sha256':hashlib.sha256(a.cases.read_bytes()).hexdigest()}
a.receipt.write_text(json.dumps(receipt, indent=2)+'\n')
print(json.dumps(receipt, indent=2))
