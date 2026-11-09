#!/usr/bin/env python3
"""Audit two explicit profile constraints, without calling a peer decoder's validator."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path

# ISO/IEC 21122-2 profile constraints. This deliberately checks only precision
# and vertical decomposition, not a complete profile or buffer-model validator.
PROFILES = {
    0x3240: ('Main420.12', 12, 1),
    0x3540: ('Main422.10', 10, 1),
    0x3a40: ('Main444.12', 12, 1),
    0x3e40: ('Main4444.12', 12, 1),
    0x6ec0: ('MLS.12', 12, 2),
}


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def fields(path):
    data = path.read_bytes()
    assert data[:2] == b'\xff\x10'
    at = 2
    picture = None
    depths = None
    while data[at:at + 2] != b'\xff\x20':
        marker = int.from_bytes(data[at:at + 2], 'big')
        size = int.from_bytes(data[at + 2:at + 4], 'big')
        assert size >= 2 and at + 2 + size <= len(data)
        payload = data[at + 4:at + 2 + size]
        if marker == 0xff12:
            assert len(payload) == 24
            picture = dict(profile=int.from_bytes(payload[4:6], 'big'),
                           level=int.from_bytes(payload[6:8], 'big'), nly=payload[22] & 15)
        if marker == 0xff13:
            depths = list(payload[::2])
        at += 2 + size
    assert picture is not None and depths is not None
    return picture, depths


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('run', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    assert not args.output.exists()
    cases = args.run / 'matrix/cases.jsonl'
    selected = [r for r in map(json.loads, cases.read_text().splitlines())
                if r['producer'] == 'zenjpegxs+SVT-byte-control']
    assert len(selected) == 133
    results = []
    for row in selected:
        path = args.run / 'matrix' / (row['id'] + '.jxs')
        picture, depths = fields(path)
        name, maximum_depth, maximum_nly = PROFILES[picture['profile']]
        violations = []
        if max(depths) > maximum_depth:
            violations.append('precision_exceeds_declared_profile')
        if picture['nly'] > maximum_nly:
            violations.append('vertical_levels_exceed_declared_profile')
        results.append(dict(id=row['id'], sha256=sha(path), profile=name,
                            depth=max(depths), nly=picture['nly'], violations=violations))
    receipt = dict(scope='Only profile precision and vertical decomposition; passing these two checks is not full conformance.',
                   cases_sha256=sha(cases), tool_sha256=sha(Path(__file__)),
                   checked=len(results), affected=sum(bool(r['violations']) for r in results),
                   violations=dict(Counter(v for r in results for v in r['violations'])),
                   cases=results)
    args.output.write_text(json.dumps(receipt, separators=(',', ':')) + '\n')
    assert args.output.stat().st_size < 30000
    print(json.dumps({k: v for k, v in receipt.items() if k != 'cases'}, indent=2))


if __name__ == '__main__':
    main()
