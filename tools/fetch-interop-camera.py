#!/usr/bin/env python3
"""Fetch explicitly selected public camera controls with upstream frozen digests."""
import argparse
import hashlib
import json
from pathlib import Path
import tomllib
import urllib.request

REVISION = '9b39dacd5efe88850bf0d43d21b09f01c0e4ce7f'
MANIFEST = f'https://raw.githubusercontent.com/lukaj99/ticoraw/{REVISION}/conformance/manifest.toml'


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--ids', default='zf_he,zf_hestar')
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    data = urllib.request.urlopen(MANIFEST, timeout=60).read()
    (args.output / 'upstream-manifest.toml').write_bytes(data)
    entries = tomllib.loads(data.decode())['sample']
    selected = entries if args.ids == 'all' else [s for s in entries if s['id'] in args.ids.split(',')]
    assert selected and (args.ids == 'all' or len(selected) == len(args.ids.split(',')))
    receipt = dict(manifest_url=MANIFEST, manifest_sha256=hashlib.sha256(data).hexdigest(), samples=[])
    for sample in selected:
        path = args.output / (sample['id'] + '.NEF')
        digest = hashlib.sha256()
        with urllib.request.urlopen(sample['url'], timeout=120) as source, path.open('xb') as target:
            while chunk := source.read(1024 * 1024):
                digest.update(chunk)
                target.write(chunk)
        assert path.stat().st_size == sample['nef_bytes'], sample['id']
        assert digest.hexdigest() == sample['nef_sha256'], sample['id']
        receipt['samples'].append(dict(sample, path=path.name))
        (args.output / 'receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
        print(sample['id'], path.stat().st_size, digest.hexdigest(), flush=True)


if __name__ == '__main__':
    main()
