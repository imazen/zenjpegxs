#!/usr/bin/env python3
"""Run the actual SDK MTL plugin through kernel-socket ST2110-22 loopback.

The explicit test-only EAL interposer selects bounded ordinary memory, never
PCI devices or hugepages. C and Rust use the same transport and plugin binary.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import struct

ROOT=Path(__file__).resolve().parents[1]


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser=argparse.ArgumentParser(__doc__)
    parser.add_argument('mtl',type=Path)
    parser.add_argument('framework',type=Path)
    parser.add_argument('media',type=Path)
    parser.add_argument('output',type=Path)
    parser.add_argument('--cases',help='Explicit comma-separated subset; otherwise every listed format')
    args=parser.parse_args()
    mtl,framework,media,output=[p.resolve() for p in [args.mtl,args.framework,args.media,args.output]]
    output.mkdir(parents=True,exist_ok=False)
    build=json.loads((mtl/'progress.json').read_text());assert build['stage']=='complete'
    plugin=Path(build['install_prefix'])/'lib/libst_plugin_st22_svt_jpeg_xs.so'
    bridge=framework/'bridge-build/libzenjpegxs-framework.so'
    cases={'422-8':'YUV422PLANAR8','422-10':'YUV422PLANAR10LE','422-12':'YUV422PLANAR12LE',
           '420-8':'YUV420PLANAR8','444-10':'YUV444PLANAR10LE','444-12':'YUV444PLANAR12LE',
           'rgb-10':'GBRPLANAR10LE','rgb-12':'GBRPLANAR12LE','422-10-msb':'YUV422PLANAR16LE'}
    selected=set(args.cases.split(',')) if args.cases else set(cases)
    assert selected and selected<=set(cases),'unknown/empty case selection'
    meta=dict(stage='build',pid=os.getpid(),started_utc=datetime.now(timezone.utc).isoformat(),
              available_cases=cases,selected_cases=sorted(selected),completed=[],commands=[],
              binaries_sha256={p.name:sha(p) for p in [plugin,bridge,media]},
              transport='MTL26.09 kernel:lo, UDP3120, explicit no-huge/no-PCI EAL test control')
    env=os.environ.copy();env.update(build['runtime_environment'])
    env.pop('LD_PRELOAD',None);env.pop('XS_RUST_RECEIPT',None)

    def save():
        meta['last_check_utc']=datetime.now(timezone.utc).isoformat()
        (output/'progress.json').write_text(json.dumps(meta,indent=2)+'\n')

    def run(name,command,environment=env):
        meta['stage']=name;meta['commands'].append(dict(name=name,argv=list(map(str,command))));save()
        with (output/(name+'.log')).open('xb') as log:
            result=subprocess.run(list(map(str,command)),stdout=log,stderr=subprocess.STDOUT,env=environment,timeout=30)
        if result.returncode:raise RuntimeError(f'{name} failed: {output/(name+".log")}')

    try:
        gate=output/'build'
        run('configure',['cmake','-S',ROOT/'tools/mtl-gate','-B',gate,'-G','Ninja','-DCMAKE_BUILD_TYPE=Release'])
        run('build',['cmake','--build',gate,'--parallel','4'])
        for case,fmt in cases.items():
            if case not in selected:continue
            # The transport refuses codestreams below its packet-budget minimum.
            # These 192x128,4bpp controls exceed that bound without changing it.
            prefix=output/case
            sampling,depth,*alignment=case.split('-')
            run(case+'-fixture',[media,'fixture',prefix,sampling,depth,192,128,4,4])
            fixture=json.loads(prefix.with_suffix('.json').read_text())
            source=prefix.with_suffix('.input.raw')
            expected=prefix.with_suffix('.decoded.raw')
            if alignment:
                # Same ten-bit samples and native pixels in MTL's MSB carrier.
                def aligned(path):
                    destination=path.with_name(path.name+'.msb')
                    destination.write_bytes(b''.join(struct.pack('<H',word[0]<<6)
                        for word in struct.iter_unpack('<H',path.read_bytes())))
                    return destination
                source,expected=aligned(source),aligned(expected)
            config=output/(case+'-plugin.json')
            config.write_text(json.dumps(dict(log_level='error',encoder=dict(decomp_v=2,decomp_h=5,
                slice_height=16,quantization='deadzone',coding_signs='disable',coding_sigf=True,
                coding_vpred='disable',rc='precinct_padding',coding_raw=True,cap_compat=False,
                rct=case.startswith('rgb'),cpu_profile='latency',asm='max')))+'\n')
            for arm,wire in [(arm,wire) for arm in ['C','Rust'] for wire in [False,True]]:
                name=case+'-'+arm+('-wire' if wire else '-pixels')
                runtime=Path.home()/'tmp'/('zenjpegxs-mtl-'+str(os.getpid())+'-'+name)
                runtime.mkdir(exist_ok=False)
                current=env.copy()
                current['RUNTIME_DIRECTORY']=str(runtime)
                current['SVT_JXS_MTL_PLUGIN_CONFIG']=str(config)
                current['LD_PRELOAD']=str(gate/'libmtl-nohuge.so')
                if arm=='Rust':
                    current['LD_PRELOAD']=str(bridge)+':'+current['LD_PRELOAD']
                    current['XS_RUST_RECEIPT']=str(output/(name+'.receipt.json'))
                decoded=output/(name+('.jxs' if wire else '.raw'))
                run(name,[gate/'mtl-loopback',source,decoded,plugin,
                          4,fmt,fixture['width'],fixture['height'],0,int(wire)],current)
                assert decoded.read_bytes()==(prefix.with_suffix('.jxs') if wire else expected).read_bytes(),name+' byte mismatch'
                if arm=='Rust':
                    receipt=json.loads((output/(name+'.receipt.json')).read_text())
                    assert receipt['encode_frames']==4 and receipt['decode_frames']==(0 if wire else 4)
            meta['completed'].append(case);save()
        meta['stage']='complete'
        meta['artifacts_sha256']={p.name:sha(p) for p in output.iterdir() if p.is_file() and p.name!='progress.json'}
    except BaseException as error:
        meta.update(stage='failed',failure=repr(error));raise
    finally:save()
    print(json.dumps(dict(stage=meta['stage'],completed=meta['completed']),indent=2))


if __name__=='__main__':main()
