#!/usr/bin/env python3
"""Exercise the pinned GStreamer plugin with C and private Rust frame backends."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess


def main():
    parser=argparse.ArgumentParser(__doc__)
    parser.add_argument('gst',type=Path)
    parser.add_argument('framework',type=Path)
    parser.add_argument('fixtures',type=Path)
    parser.add_argument('output',type=Path)
    parser.add_argument('--mode',choices=['progressive','tff','bff'],default='progressive')
    args=parser.parse_args()
    gst,framework,fixtures,output=[p.resolve() for p in [args.gst,args.framework,args.fixtures,args.output]]
    output.mkdir(parents=True,exist_ok=False)
    build=json.loads((gst/'progress.json').read_text());assert build['stage']=='complete'
    launcher=gst/'install/usr/local/bin/gst-launch-1.0'
    bridge=framework/'bridge-build/libzenjpegxs-framework.so'
    cases=[(fmt,depth) for fmt in ['420','422','444'] for depth in [8,10,12]]
    meta=dict(stage='start',pid=os.getpid(),started_utc=datetime.now(timezone.utc).isoformat(),
              cases=[f'{f}-{d}' for f,d in cases],mode=args.mode,completed=[],commands=[],
              binaries_sha256={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in [launcher,bridge]})

    def save():
        meta['last_check_utc']=datetime.now(timezone.utc).isoformat()
        (output/'progress.json').write_text(json.dumps(meta,indent=2)+'\n')

    def run(name,pipeline,rust=False):
        command=[str(launcher),'-q',*map(str,pipeline)]
        env=os.environ.copy();env.update(build['runtime_environment'])
        env['GST_REGISTRY']=str(output/(name+'-registry.bin'))
        env.pop('LD_PRELOAD',None);env.pop('XS_RUST_RECEIPT',None)
        if rust:
            env['LD_PRELOAD']=str(bridge);env['XS_RUST_RECEIPT']=str(output/(name+'.receipt.json'))
        meta['stage']=name;meta['commands'].append(dict(name=name,argv=command,rust=rust));save()
        with (output/(name+'.log')).open('xb') as log:
            result=subprocess.run(command,env=env,stdout=log,stderr=subprocess.STDOUT,timeout=60)
        if result.returncode:raise RuntimeError(f'{name} failed: {output/(name+".log")}')
        if rust:
            receipt=json.loads((output/(name+'.receipt.json')).read_text())
            required=4*(1 if args.mode=='progressive' else 2)*(2 if name.endswith('-pipeline') else 1)
            assert receipt['encode_frames']+receipt['decode_frames']>=required

    def equal(a,b):
        if a.read_bytes()!=b.read_bytes():raise ValueError(f'mismatch: {a} / {b}')

    try:
        for fmt,depth in cases:
            case=f'{fmt}-{depth}';prefix=fixtures/case
            fixture=json.loads(prefix.with_suffix('.json').read_text())
            rawfmt={'420':'i420','422':'y42b','444':'y444'}[fmt] if depth==8 else {'420':'i420','422':'i422','444':'y444'}[fmt]+f'-{depth}le'
            sampling={'420':'YCbCr-4:2:0','422':'YCbCr-4:2:2','444':'YCbCr-4:4:4'}[fmt]
            encode=['filesrc',f'location={prefix.with_suffix(".input.raw")}','!','rawvideoparse',
                    f'format={rawfmt}','width=64','height=48','framerate=25/1',
                    *([] if args.mode=='progressive' else ['interlaced=true',f'top-field-first={str(args.mode=="tff").lower()}']), '!',
                    'svtjpegxsenc','threads=4','bits-per-pixel=4','decomp-v=2','decomp-h=5',
                    'slice-height=16','quant-mode=0','rate-control-mode=1','coding-signs=0',
                    'coding-raw=true','cap-compat=false']
            if args.mode!='progressive':
                # rawvideoparse marks field order on buffers; negotiate the
                # explicit caps field required by the JPEG XS sink template.
                boundary=encode.index('svtjpegxsenc')
                encode[boundary:boundary]=[
                    f'video/x-raw,interlace-mode=(string)interleaved,field-order=(string){"top" if args.mode=="tff" else "bottom"}-field-first','!']
            caps=f'image/x-jxsc,alignment=(string)frame,interlace-mode=(string)progressive,sampling=(string){sampling},depth=(int){depth},width=(int)64,height=(int)48,framerate=(fraction)25/1'
            if args.mode!='progressive':
                caps=caps.replace('interlace-mode=(string)progressive',
                                  f'interlace-mode=(string)fields,field-order=(string){"top" if args.mode=="tff" else "bottom"}-field-first')
            control_stream=prefix.with_suffix('.jxs') if args.mode=='progressive' else output/(case+'-C.jxs')
            control_pixels=prefix.with_suffix('.decoded.raw') if args.mode=='progressive' else output/(case+'-C.raw')
            for arm in ['C','Rust']:
                encoded=output/(case+'-'+arm+'.jxs')
                run(case+'-'+arm+'-encode',encode+['!','filesink',f'location={encoded}'],arm=='Rust')
                assert encoded.stat().st_size==prefix.with_suffix('.jxs').stat().st_size
                if args.mode=='progressive' or arm=='Rust':equal(encoded,control_stream)
                decoded=output/(case+'-'+arm+'.raw')
                run(case+'-'+arm+'-decode',['filesrc',f'location={encoded}','blocksize=1536','!',caps,
                    '!','svtjpegxsdec','threads=4','!','filesink',f'location={decoded}'],arm=='Rust')
                assert decoded.stat().st_size==prefix.with_suffix('.decoded.raw').stat().st_size
                if args.mode=='progressive' or arm=='Rust':equal(decoded,control_pixels)
                pipeline=output/(case+'-'+arm+'-pipeline.raw')
                run(case+'-'+arm+'-pipeline',encode+['!','svtjpegxsdec','threads=4','!','filesink',f'location={pipeline}'],arm=='Rust')
                equal(pipeline,control_pixels)
            meta['completed'].append(case);save()
    except BaseException as error:
        meta.update(stage='failed',failure=repr(error));save();raise
    meta['stage']='complete'
    meta['artifacts_sha256']={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in output.iterdir() if p.is_file() and p.name!='progress.json'}
    save();print(json.dumps(dict(stage='complete',completed=meta['completed']),indent=2))


if __name__=='__main__':main()
