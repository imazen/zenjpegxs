#!/usr/bin/env python3
"""Build a separately labelled Br=4 diagnostic; never overwrite published-crate controls."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
ENCODER_SHA256 = '848d6eb3e8eec9737cd3bc0bc3d0cf8a997789e5c7582c8237c74aa6f237a2fd'


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('source', type=Path, help='cargo read oxideav-jpegxs==0.0.9 --path-only')
    parser.add_argument('output', type=Path)
    parser.add_argument('--target', type=Path, required=True)
    parser.add_argument('--published-binary', type=Path, required=True)
    parser.add_argument('--no-prediction', action='store_true')
    args = parser.parse_args()
    source, out = args.source.resolve(), args.output.resolve()
    assert sha(source / 'src/encoder.rs') == ENCODER_SHA256
    out.mkdir(parents=True, exist_ok=False)
    meta = dict(stage='prepare', started_utc=datetime.now(timezone.utc).isoformat(),
                label='private Br=4 diagnostic, not published oxideav-jpegxs interoperability',
                source_encoder_sha256=ENCODER_SHA256)

    def save():
        (out / 'progress.json').write_text(json.dumps(meta, indent=2) + '\n')

    try:
        # Preserve the unmodified published-crate binary before using a shared target.
        original = args.published_binary
        shutil.copy2(original, out / 'published-control')
        meta['published_binary_sha256'] = sha(out / 'published-control')
        peer = out / 'oxideav-jpegxs'
        shutil.copytree(source, peer)
        encoder = peer / 'src/encoder.rs'
        text = encoder.read_text()
        before = '        ss: 8,\n        br: 8,\n        nlx,'
        after = '        ss: 8,\n        br: 4,\n        nlx,'
        assert text.count(before) == 1
        encoder.write_text(text.replace(before, after))
        if args.no_prediction:
            text = encoder.read_text()
            for selector in ['if s11 == best {', 'else if s10 == best {']:
                assert text.count(selector) == 1
                text = text.replace(selector, selector.replace('if ', 'if false && '))
            encoder.write_text(text)
            meta['additional_diagnostic_change'] = 'Exclude vertical-prediction candidates; raw/no-prediction/significance remain available.'
        meta['patched_encoder_sha256'] = sha(encoder)
        meta['patch'] = dict(before=before, after=after)
        harness = out / 'harness'
        shutil.copytree(ROOT / 'tools/interop-gate', harness)
        manifest = harness / 'Cargo.toml'
        manifest.write_text(manifest.read_text().replace('../../rust/', str(ROOT / 'rust') + '/') +
                            f'\n[patch.crates-io]\noxideav-jpegxs = {{ path = "{peer}" }}\n')
        main_source = harness / 'src/main.rs'
        main_source.write_text(main_source.read_text().replace('../../../rust/', str(ROOT / 'rust') + '/'))
        meta['stage'] = 'build'
        save()
        command = ['cargo', 'build', '--release', '--manifest-path', str(manifest), '--target-dir', str(args.target)]
        meta['command'] = command
        with (out / 'build.log').open('xb') as log:
            subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=True)
        shutil.copy2(args.target / 'release/zenjpegxs-interop-gate', out / 'br4-diagnostic')
        meta.update(stage='complete', binary_sha256=sha(out / 'br4-diagnostic'),
                    manifest_sha256=sha(manifest), lock_sha256=sha(harness / 'Cargo.lock'))
        assert meta['binary_sha256'] != meta['published_binary_sha256'], 'diagnostic must use the rebuilt binary'
    except BaseException as error:
        meta.update(stage='failed', failure=repr(error))
        raise
    finally:
        save()
    print(json.dumps(meta, indent=2))


if __name__ == '__main__':
    main()
