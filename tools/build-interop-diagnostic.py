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
DWT_SHA256 = 'e9097f50e5ae3133c814427f1809dd0f2a8c07ebc87d615e2762d3eef0e1dcc8'

# Transposition exchanges the two existing one-dimensional passes. This is an
# order-isolation experiment, not a replacement production transform kernel.
AXIS_WRAPPERS = r'''
fn triage_transpose(input: &[i32], w: usize, h: usize) -> Vec<i32> {
    let mut result = vec![0; input.len()];
    for y in 0..h { for x in 0..w { result[x*h+y] = input[y*w+x]; } }
    result
}
pub fn inverse_2d(w:usize,h:usize,ll:&[i32],hl:&[i32],lh:&[i32],hh:&[i32],out:&mut[i32])->Result<()> {
    let (lw,hw,lhh,hhh)=(w.div_ceil(2),w/2,h.div_ceil(2),h/2);
    let mut transposed=vec![0;out.len()];
    triage_original_inverse_2d(h,w,&triage_transpose(ll,lw,lhh),&triage_transpose(lh,lw,hhh),
        &triage_transpose(hl,hw,lhh),&triage_transpose(hh,hw,hhh),&mut transposed)?;
    out.copy_from_slice(&triage_transpose(&transposed,h,w)); Ok(())
}
pub fn forward_2d(w:usize,h:usize,input:&[i32],ll:&mut[i32],hl:&mut[i32],lh:&mut[i32],hh:&mut[i32])->Result<()> {
    let (lw,hw,lhh,hhh)=(w.div_ceil(2),w/2,h.div_ceil(2),h/2);
    let (mut a,mut b,mut c,mut d)=(vec![0;ll.len()],vec![0;lh.len()],vec![0;hl.len()],vec![0;hh.len()]);
    triage_original_forward_2d(h,w,&triage_transpose(input,w,h),&mut a,&mut b,&mut c,&mut d)?;
    ll.copy_from_slice(&triage_transpose(&a,lhh,lw)); hl.copy_from_slice(&triage_transpose(&c,lhh,hw));
    lh.copy_from_slice(&triage_transpose(&b,hhh,lw)); hh.copy_from_slice(&triage_transpose(&d,hhh,hw)); Ok(())
}
'''


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('source', type=Path, help='cargo read oxideav-jpegxs==0.0.9 --path-only')
    parser.add_argument('output', type=Path)
    parser.add_argument('--target', type=Path, required=True)
    parser.add_argument('--published-binary', type=Path, required=True)
    parser.add_argument('--no-prediction', action='store_true')
    parser.add_argument('--swap-axis-order', action='store_true')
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
        if args.swap_axis_order:
            dwt = peer / 'src/dwt.rs'
            assert sha(dwt) == DWT_SHA256
            text = dwt.read_text()
            for name in ['inverse_2d', 'forward_2d']:
                before_name = f'pub fn {name}('
                assert text.count(before_name) == 1
                text = text.replace(before_name, f'fn triage_original_{name}(')
            dwt.write_text(text + AXIS_WRAPPERS)
            meta['axis_order_diagnostic'] = dict(original_sha256=DWT_SHA256,
                patched_sha256=sha(dwt), wrappers=AXIS_WRAPPERS)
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
