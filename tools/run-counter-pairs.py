#!/usr/bin/env python3
"""Run reversed-order codec counter pairs through the existing gated profiler."""
import argparse
import csv
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import subprocess
import sys


def main():
    p=argparse.ArgumentParser(__doc__)
    for name in ['before','after','inputs','stream','output']:
        p.add_argument(name,type=Path)
    p.add_argument('--arm',required=True,choices=['rust-encode','rust-encode-reused','c-encode','c-encode-owned','rust-decode','c-decode'])
    p.add_argument('--mode',choices=['uniform','deadzone','lossless'],default='uniform')
    p.add_argument('--cpus',default='0')
    p.add_argument('--id', default='1003')
    p.add_argument('--edge', type=int, default=1024)
    p.add_argument('--events',default='{cpu_core/cpu-cycles/u,cpu_core/instructions/u,cpu_core/branch-instructions/u,cpu_core/branch-misses/u},task-clock,context-switches,page-faults')
    a=p.parse_args()
    for binary in [a.before,a.after]:
        assert binary.is_file() and os.access(binary,os.X_OK),binary
    assert a.stream.is_file()
    with (a.inputs/'inputs/inputs.tsv').open() as source:
        rows = [r for r in csv.DictReader(source, delimiter='\t') if r['id']==a.id and r['long_edge']==str(a.edge)]
    assert len(rows)==1, (a.id,a.edge)
    assert (a.inputs/'inputs'/rows[0]['path']).is_file()
    a.output.mkdir(parents=True,exist_ok=False)
    meta=dict(stage='prepare',pid=os.getpid(),completed=[],required=4)
    def save():
        meta['last_check_utc']=datetime.now(timezone.utc).isoformat()
        (a.output/'counter-pairs-progress.json').write_text(json.dumps(meta,indent=2)+'\n')
    save()
    env=dict(os.environ)
    for key in ['XS_BENCH_UNIFORM','XS_BENCH_LOSSLESS']:
        env.pop(key,None)
    try:
        for pair in [0,1]:
            for version in (['before','after'] if pair==0 else ['after','before']):
                command=[sys.executable,str(Path(__file__).with_name('profile-performance.py')),
                    str(getattr(a,version).resolve()),str(a.inputs.resolve()),str(a.output.resolve()),
                    '--tool','stat','--arm',a.arm,'--frames','300','--cpus',a.cpus,'--id',a.id,'--edge',str(a.edge),
                    '--tag',f'pair-{pair}-{version}','--stream',str(a.stream.resolve()),'--events',a.events]
                if a.mode!='deadzone':command.append('--'+a.mode)
                meta.update(stage=f'pair-{pair}-{version}',command=command)
                save()
                child=subprocess.Popen(command,env=env)
                meta['child_pid']=child.pid
                save()
                rc=child.wait()
                assert rc==0,(meta['stage'],rc)
                meta['completed'].append(meta['stage'])
                save()
        meta['stage']='complete'
    except BaseException as error:
        meta.update(stage='failed',failure=repr(error))
        raise
    finally:
        save()


if __name__=='__main__':
    main()
