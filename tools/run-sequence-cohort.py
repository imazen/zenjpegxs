#!/usr/bin/env python3
"""Freeze sources, then run balanced burst and paced changing-video controls.

The caller holds the host's heavy-work lock. Each child has its own resource
receipt; all source/input/binary identities and failed runs are retained.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tarfile

ROOT=Path(__file__).resolve().parents[1]


def sha(path):
    digest=hashlib.sha256()
    with path.open('rb') as handle:
        while chunk:=handle.read(1024*1024):digest.update(chunk)
    return digest.hexdigest()


def main():
    parser=argparse.ArgumentParser(__doc__)
    parser.add_argument('binary',type=Path)
    parser.add_argument('input',type=Path)
    parser.add_argument('output',type=Path)
    parser.add_argument('--cpus',default='2,3,4,5')
    parser.add_argument('--heavy',default=os.environ.get('RUN_HEAVY','run-heavy'))
    parser.add_argument('--decode-batch',type=int,default=4)
    parser.add_argument('--rounds',type=int,default=120)
    args=parser.parse_args()
    assert args.rounds>=120
    binary,source,output=[p.resolve() for p in [args.binary,args.input,args.output]]
    output.mkdir(parents=True,exist_ok=False)
    assert 'target-cpu=native' not in os.environ.get('RUSTFLAGS','')
    paths=set()
    for pattern in ['rust/crates/zenjpegxs/src/**/*.rs','rust/crates/zenjpegxs-cref/examples/**/*.rs',
                    'rust/crates/zenjpegxs-cref/shims/*','reference/patches/*.patch']:
        paths.update(p for p in ROOT.glob(pattern) if p.is_file())
    paths.update(ROOT/p for p in ['rust/Cargo.toml','rust/Cargo.lock',
        'rust/crates/zenjpegxs/Cargo.toml','rust/crates/zenjpegxs-cref/Cargo.toml',
        'rust/crates/zenjpegxs-cref/build.rs','reference/upstream-revision.txt',
        'reference/upstream-tree.lock.json','tools/verify-reference.py',
        'tools/run-sequence-cohort.py','tools/streaming-latency-report.py'])
    files={str(p.relative_to(ROOT)):sha(p) for p in sorted(paths)}
    with tarfile.open(output/'source-snapshot.tar.gz','x:gz') as archive:
        for p in sorted(paths):archive.add(p,arcname=str(p.relative_to(ROOT)),recursive=False)
    meta=dict(stage='start',pid=os.getpid(),started_utc=datetime.now(timezone.utc).isoformat(),
        binary_sha256=sha(binary),input_sha256=sha(source),source_files_sha256=files,
        rustc=subprocess.check_output(['rustc','-Vv'],text=True),
        cpu_model=[s.split(':',1)[1].strip() for s in subprocess.check_output(['lscpu'],text=True).splitlines()
                   if s.startswith('Model name:')],
        frames=60,rounds_per_arm=args.rounds,threads=4,cpus=args.cpus,bpp=4,decode_batch=args.decode_batch,
        required_runs=9,completed=[],commands=[])
    def save():
        meta['last_check_utc']=datetime.now(timezone.utc).isoformat()
        (output/'progress.json').write_text(json.dumps(meta,indent=2)+'\n')
    try:
        with (output/'reference-check.log').open('xb') as log:
            subprocess.run(['python3',str(ROOT/'tools/verify-reference.py')],stdout=log,stderr=subprocess.STDOUT,check=True)
        for pair in range(1,4):
            arms=['pipeline-c','pipeline-rust'] if pair%2 else ['pipeline-rust','pipeline-c']
            for stage,period in [('pipeline',0),*((a,16666667) for a in arms)]:
                name=f'pair-{pair}-{stage}'
                command=[args.heavy,'--mem','12G','--jobs','4','--',
                         str(binary),str(source),'60','4','4',args.cpus,str(args.rounds),stage,str(period),str(args.decode_batch)]
                meta['stage']=name;meta['commands'].append(dict(name=name,argv=command));save()
                with (output/(name+'.log')).open('xb') as log:
                    child=subprocess.Popen(command,stdout=log,stderr=subprocess.STDOUT)
                    meta['child_wrapper_pid']=child.pid;save()
                    code=child.wait()
                if code:raise RuntimeError(f'{name} exited {code}')
                rows=[json.loads(s) for s in (output/(name+'.log')).read_text().splitlines() if s.startswith('{')]
                assert len(rows)==args.rounds*(2 if stage=='pipeline' else 1)
                expected_arms=['C','Rust'] if stage=='pipeline' else ['C' if stage=='pipeline-c' else 'Rust']
                for arm in expected_arms:
                    assert sorted(r['round'] for r in rows if r['arm']==arm)==list(range(args.rounds))
                assert all(sha(ROOT/name)==expected for name,expected in files.items()),'source changed during cohort'
                assert sha(binary)==meta['binary_sha256'] and sha(source)==meta['input_sha256']
                meta['completed'].append(dict(name=name,sha256=sha(output/(name+'.log'))));save()
        meta['stage']='complete'
    except BaseException as error:
        meta.update(stage='failed',failure=repr(error));raise
    finally:save()
    print(json.dumps(dict(stage='complete',runs=len(meta['completed'])),indent=2))


if __name__=='__main__':main()
