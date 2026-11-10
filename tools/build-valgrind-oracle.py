#!/usr/bin/env python3
"""Build a private current Valgrind without changing the system installation."""
import argparse
from datetime import datetime,timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tarfile
import urllib.request

VERSION='3.28.0'
URL=f'https://sourceware.org/pub/valgrind/valgrind-{VERSION}.tar.bz2'
# Published by https://valgrind.org/downloads/current.html on2026-11-09.
SHA1='ed9297806b5d35ef3e885ca5efbe507a66b37007'


def main():
    parser=argparse.ArgumentParser(__doc__)
    parser.add_argument('output',type=Path)
    parser.add_argument('--jobs',type=int,default=4)
    args=parser.parse_args()
    output=args.output.resolve();output.mkdir(parents=True,exist_ok=False)
    meta=dict(stage='download',pid=os.getpid(),started_utc=datetime.now(timezone.utc).isoformat(),
              version=VERSION,url=URL,commands=[])
    def save():
        meta['last_check_utc']=datetime.now(timezone.utc).isoformat()
        (output/'progress.json').write_text(json.dumps(meta,indent=2)+'\n')
    def run(name,command,cwd=output):
        meta['stage']=name;meta['commands'].append(list(map(str,command)));save()
        with (output/(name+'.log')).open('xb') as log:
            result=subprocess.run(list(map(str,command)),cwd=cwd,stdout=log,stderr=subprocess.STDOUT)
        if result.returncode:raise RuntimeError(f'{name} failed({result.returncode}): {output/(name+".log")}')
    try:
        save();archive=output/'source.tar.bz2'
        with urllib.request.urlopen(URL,timeout=60) as source,archive.open('xb') as target:
            while chunk:=source.read(1024*1024):target.write(chunk)
        data=archive.read_bytes();assert hashlib.sha1(data).hexdigest()==SHA1
        meta['archive_sha256']=hashlib.sha256(data).hexdigest();save()
        with tarfile.open(archive) as source:source.extractall(output,filter='data')
        source=output/f'valgrind-{VERSION}'
        run('configure',[source/'configure',f'--prefix={output}/install','--enable-only64bit'],source)
        run('build',['make',f'-j{args.jobs}'],source)
        run('install',['make','install'],source)
        binary=output/'install/bin/valgrind'
        meta['installed_version']=subprocess.check_output([str(binary),'--version'],text=True).strip()
        assert meta['installed_version']==f'valgrind-{VERSION}'
        meta.update(stage='complete',launcher_sha256=hashlib.sha256(binary.read_bytes()).hexdigest())
    except BaseException as error:
        meta.update(stage='failed',failure=repr(error));raise
    finally:save()
    print(json.dumps(dict(stage=meta['stage'],version=meta['installed_version']),indent=2))


if __name__=='__main__':main()
