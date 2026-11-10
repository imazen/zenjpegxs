#!/usr/bin/env python3
"""Build the SDK-pinned GStreamer plugin in an isolated install tree."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
import shutil
from pathlib import Path
import subprocess
import tarfile
import urllib.request

PIN = '8ca913845a142ebbea86eede74292d840f12a046'
URL = f'https://github.com/GStreamer/gstreamer/archive/{PIN}.tar.gz'


def main():
    parser=argparse.ArgumentParser(__doc__)
    parser.add_argument('output',type=Path)
    parser.add_argument('--c-prefix',type=Path,required=True)
    parser.add_argument('--jobs',type=int,default=4)
    parser.add_argument('--resume',action='store_true')
    args=parser.parse_args()
    output=args.output.resolve()
    if not args.resume: output.mkdir(parents=True,exist_ok=False)
    prefix=args.c_prefix.resolve()
    pc=list(prefix.glob('lib*/pkgconfig/SvtJpegxs.pc'))
    if len(pc)!=1:raise ValueError('Expected one pinned SDK pkg-config record')
    meta=dict(stage='download',pid=os.getpid(),source_url=URL,source_revision=PIN,
              started_utc=datetime.now(timezone.utc).isoformat(),commands=[])
    attempt=1
    if args.resume:
        previous=json.loads((output/'progress.json').read_text())
        assert previous['source_revision']==PIN and previous['stage']=='failed'
        attempt=previous.get('attempt',1)+1
        shutil.copy2(output/'progress.json',output/f'progress-attempt-{attempt-1}.json')
        meta=previous
        meta.pop('failed_command',None);meta.pop('exit_code',None)
    meta['attempt']=attempt;meta['pid']=os.getpid()

    def save():
        meta['last_check_utc']=datetime.now(timezone.utc).isoformat()
        (output/'progress.json').write_text(json.dumps(meta,indent=2)+'\n')

    def run(name,command,cwd=output,env=None):
        meta['stage']=name;meta['commands'].append(dict(name=name,argv=[str(v) for v in command]));save()
        logfile=output/(('attempt-'+str(attempt)+'-' if attempt>1 else '')+name+'.log')
        with logfile.open('xb') as log:
            result=subprocess.run([str(v) for v in command],cwd=cwd,env=env,stdout=log,stderr=subprocess.STDOUT)
        if result.returncode:
            meta.update(stage='failed',failed_command=name,exit_code=result.returncode);save()
            raise SystemExit(f'{name} failed: {output/(name+".log")}')

    if not args.resume:
        save()
        archive=output/'gstreamer-source.tar.gz'
        with urllib.request.urlopen(URL,timeout=60) as response,archive.open('xb') as target:
            while chunk:=response.read(1024*1024):target.write(chunk)
        meta['archive_sha256']=hashlib.sha256(archive.read_bytes()).hexdigest()
        meta['stage']='extract';save()
        with tarfile.open(archive) as source:
            source.extractall(output,filter='data')
    source=output/f'gstreamer-{PIN}'
    env=os.environ.copy()
    env['PKG_CONFIG_PATH']=str(pc[0].parent)+os.pathsep+env.get('PKG_CONFIG_PATH','')
    env['LD_LIBRARY_PATH']=str(pc[0].parent.parent)+os.pathsep+env.get('LD_LIBRARY_PATH','')
    # Use system build tools; source archives have no Git hook installation.
    meson=shutil.which('meson')
    env['PATH']='/usr/bin:/bin'
    build=output/'build'
    run('configure',[meson,'setup',build,source,'--wrap-mode=nodownload','-Dlibdir=lib',
        '-Dauto_features=disabled','-Dtools=enabled','-Dbase=enabled','-Dgood=disabled',
        '-Dugly=disabled','-Dbad=enabled','-Dlibav=disabled','-Ddevtools=disabled',
        '-Dges=disabled','-Drtsp_server=disabled','-Dgst-examples=disabled','-Dpython=disabled',
        '-Dsharp=disabled','-Dtls=disabled','-Dlibnice=disabled','-Dgtk=disabled','-Dgpl=disabled',
        '-Dgst-plugins-base:rawparse=enabled','-Dgst-plugins-base:videoconvertscale=enabled',
        '-Dgst-plugins-base:app=enabled','-Dgst-plugins-base:typefind=enabled',
        '-Dgst-plugins-bad:svtjpegxs=enabled'],env=env)
    run('build',['ninja','-C',build,f'-j{args.jobs}'],env=env)
    run('install',[meson,'install','-C',build,'--destdir',output/'install'],env=env)
    installed=output/'install/usr/local'
    env['LD_LIBRARY_PATH']=str(installed/'lib')+os.pathsep+env['LD_LIBRARY_PATH']
    env['GST_PLUGIN_PATH']=str(installed/'lib/gstreamer-1.0')
    env['GST_PLUGIN_SYSTEM_PATH']=''
    env['GST_REGISTRY']=str(output/'registry.bin')
    env['GST_REGISTRY_FORK']='no'
    run('inspect-encoder',[installed/'bin/gst-inspect-1.0','svtjpegxsenc'],env=env)
    run('inspect-decoder',[installed/'bin/gst-inspect-1.0','svtjpegxsdec'],env=env)
    artifacts=[installed/'bin/gst-launch-1.0',installed/'lib/gstreamer-1.0/libgstsvtjpegxs.so']
    meta['artifacts_sha256']={str(p.relative_to(output)):hashlib.sha256(p.read_bytes()).hexdigest() for p in artifacts}
    meta['runtime_environment']={k:env[k] for k in ['LD_LIBRARY_PATH','GST_PLUGIN_PATH','GST_PLUGIN_SYSTEM_PATH','GST_REGISTRY_FORK']}
    meta['stage']='complete';save()
    print(json.dumps(meta,indent=2))


if __name__=='__main__':main()
