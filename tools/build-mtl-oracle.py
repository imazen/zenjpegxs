#!/usr/bin/env python3
"""Prepare/build a private MTL/DPDK/plugin oracle; never provisions NICs or hugepages.

Run through run-heavy. Archives, extracted dependencies, command logs and every
attempt survive in a fresh output directory. --prepare-only permits inspection
before the first build; --resume continues without replacing earlier logs.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import urllib.request

MTL = '9762c314ed24bd628d3f808b95a94c3aa8525723' # official v26.09
ROOT = Path(__file__).resolve().parents[1]


def main():
    parser=argparse.ArgumentParser(__doc__)
    parser.add_argument('output',type=Path)
    parser.add_argument('--c-prefix',type=Path,required=True)
    parser.add_argument('--jobs',type=int,default=4)
    parser.add_argument('--install-prefix',type=Path,help='Private non-world-writable path for DPDK plugin loading')
    parser.add_argument('--prepare-only',action='store_true')
    parser.add_argument('--resume',action='store_true')
    args=parser.parse_args()
    output=args.output.resolve()
    if not args.resume:output.mkdir(parents=True,exist_ok=False)
    meta=dict(stage='prepare',pid=os.getpid(),started_utc=datetime.now(timezone.utc).isoformat(),
              mtl_revision=MTL,commands=[],archives={},attempt=1)
    if args.resume:
        meta=json.loads((output/'progress.json').read_text())
        assert meta['mtl_revision']==MTL and meta['stage'] in ['prepared','failed','complete']
        shutil.copy2(output/'progress.json',output/f'progress-attempt-{meta["attempt"]}.json')
        meta['attempt']+=1;meta['pid']=os.getpid()
        meta.pop('failed_command',None);meta.pop('exit_code',None)
    meta['builder_sha256']=hashlib.sha256(Path(__file__).read_bytes()).hexdigest()

    def save():
        meta['last_check_utc']=datetime.now(timezone.utc).isoformat()
        (output/'progress.json').write_text(json.dumps(meta,indent=2)+'\n')

    def run(name,argv,cwd=output,env=None):
        meta['stage']=name;meta['commands'].append(dict(name=name,argv=list(map(str,argv))));save()
        log=output/f'attempt-{meta["attempt"]}-{name}.log'
        with log.open('xb') as handle:
            result=subprocess.run(list(map(str,argv)),cwd=cwd,env=env,stdout=handle,stderr=subprocess.STDOUT)
        if result.returncode:
            meta.update(stage='failed',failed_command=name,exit_code=result.returncode);save()
            raise SystemExit(f'{name} failed: {log}')

    if not args.resume:
        for name,url in [
            ('mtl',f'https://github.com/OpenVisualCloud/Media-Transport-Library/archive/{MTL}.tar.gz'),
            ('dpdk','https://fast.dpdk.org/rel/dpdk-26.07.tar.xz')]:
            meta['stage']='download-'+name;save()
            archive=output/(name+'.tar'+('.gz' if name=='mtl' else '.xz'))
            with urllib.request.urlopen(url,timeout=60) as source,archive.open('xb') as target:
                while chunk:=source.read(1024*1024):target.write(chunk)
            meta['archives'][name]=dict(url=url,sha256=hashlib.sha256(archive.read_bytes()).hexdigest())
            save()
            with tarfile.open(archive) as source:source.extractall(output,filter='data')
        # Extract development packages privately: a host's unrelated pending
        # package operations must not be repaired as a side effect of this tool.
        deps=output/'debs';deps.mkdir()
        packages=['libjson-c-dev','libjson-c5','libnuma-dev','libnuma1','libpcap0.8-dev',
                  'libpcap0.8t64','libbsd-dev','libbsd0','libmd-dev','libmd0']
        run('download-build-deps',['apt-get','download',*packages],cwd=deps)
        for i,deb in enumerate(sorted(deps.glob('*.deb'))):
            run(f'extract-dep-{i}',['dpkg-deb','--extract',deb,output/'deps'])
        for pc in (output/'deps').rglob('*.pc'):
            pc.write_text(pc.read_text().replace('=/usr',f'={output}/deps/usr'))
        meta['stage']='prepared';save()
    if args.prepare_only:
        print(json.dumps(dict(stage=meta['stage'],output=str(output))));return
    mtl=output/f'Media-Transport-Library-{MTL}'
    dpdk=output/'dpdk-26.07'
    prefix=(args.install_prefix.resolve() if args.install_prefix else
            Path(meta.get('install_prefix',str(Path.home()/'tmp'/(output.name+'-install')))))
    meta['install_prefix']=str(prefix);save()
    deps=output/'deps/usr'
    if not list((output/'debs').glob('python3-pyelftools_*.deb')):
        run('download-python-dep',['apt-get','download','python3-pyelftools'],cwd=output/'debs')
        deb=next((output/'debs').glob('python3-pyelftools_*.deb'))
        run('extract-python-dep',['dpkg-deb','--extract',deb,output/'deps'])
    if not list((output/'debs').glob('systemtap-sdt-dev_*.deb')):
        run('download-usdt-dep',['apt-get','download','systemtap-sdt-dev'],cwd=output/'debs')
        deb=next((output/'debs').glob('systemtap-sdt-dev_*.deb'))
        run('extract-usdt-dep',['dpkg-deb','--extract',deb,output/'deps'])
    for pc in (output/'deps').rglob('*.pc'):
        pc.write_text(pc.read_text().replace('=/usr',f'={output}/deps/usr'))
    pc_dirs=[prefix/'lib/pkgconfig',deps/'lib/x86_64-linux-gnu/pkgconfig',
             args.c_prefix.resolve()/'lib/pkgconfig']
    lib_dirs=[prefix/'lib',deps/'lib/x86_64-linux-gnu',args.c_prefix.resolve()/'lib']
    c_args=[f'-I{deps}/include',f'-I{deps}/include/x86_64-linux-gnu']
    env=os.environ.copy()
    env.update(PKG_CONFIG_PATH=os.pathsep.join(map(str,pc_dirs)),
               PYTHONPATH=str(deps/'lib/python3/dist-packages'),
               LD_LIBRARY_PATH=os.pathsep.join(map(str,lib_dirs)),
               CFLAGS=' '.join(c_args),
               LDFLAGS=' '.join(f'-L{p} -Wl,-rpath,{p}' for p in lib_dirs))
    meson=shutil.which('meson')
    env['PATH']=str(deps/'bin')+':/usr/bin:/bin'
    patches=sorted((mtl/'patches/dpdk/26.07').glob('*.patch'))
    assert len(patches)==9
    if not meta.get('dpdk_patched'):
        for i,patch in enumerate(patches):
            run(f'dpdk-patch-{i}',['patch','--batch','--forward','--fuzz=0','-p1','-i',patch],cwd=dpdk)
        meta['dpdk_patched']={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in patches}
        save()
    if not meta.get('mtl_patched'):
        patches=sorted((ROOT/'reference/mtl-patches').glob('*.patch'))
        assert len(patches)==1
        for i,patch in enumerate(patches):
            run(f'mtl-patch-{i}',['patch','--batch','--forward','--fuzz=0','-p1','-i',patch],cwd=mtl)
        meta['mtl_patched']={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in patches}
        save()
    for name,source,options in [
        ('dpdk',dpdk,['-Dplatform=generic','-Dtests=false','-Dexamples=',
                       '-Denable_drivers=mempool/ring,mempool/stack',
                       '-Denable_libs=dmadev,ethdev,hash,mbuf,mempool,net,ring,stack,pcapng,timer',
                       '-Ddisable_apps=*']),
        ('mtl',mtl,['-Denable_usdt=true']),
        ('plugin',ROOT/'reference/SVT-JPEG-XS/mtl-plugin',[])]:
        # GCC15 diagnoses a ST40 snprintf as truncating under release Werror.
        # Qualify the supported Clang build without relaxing warning checks.
        build=output/(name+('-clang-build' if name=='mtl' else '-build'))
        build_env=env.copy()
        if name=='mtl':build_env.update(CC='/usr/bin/clang',CXX='/usr/bin/clang++')
        command=[meson,'setup',build,source,f'--prefix={prefix}','--libdir=lib',
                 '--buildtype=release','--wrap-mode=nodownload',f'-Dc_args={json.dumps(c_args)}',*options]
        if (build/'meson-private/coredata.dat').exists():command.append('--reconfigure')
        run(name+'-configure',command,env=build_env)
        run(name+'-build',['ninja','-C',build,f'-j{args.jobs}'],env=build_env)
        run(name+'-install',[meson,'install','-C',build],env=build_env)
    meta['runtime_environment']={key:env[key] for key in ['PKG_CONFIG_PATH','LD_LIBRARY_PATH']}
    meta['stage']='complete';save()
    print(json.dumps(dict(stage='complete',output=str(output))))


if __name__=='__main__':main()
