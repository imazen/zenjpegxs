#!/usr/bin/env python3
"""Compare the pinned FFmpeg frontend using C and the private Rust frame bridge.

Additional generated-fixture coverage; not the unavailable upstream sample pack.
Every subprocess, receipt and output survives under a fresh output directory.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('oracle', type=Path)
    parser.add_argument('media', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--cases', help='Explicit comma-separated subset; default tests every listed case')
    args = parser.parse_args()
    oracle, media, output = args.oracle.resolve(), args.media.resolve(), args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    ffmpeg, ffprobe = oracle/'ffmpeg-source/ffmpeg', oracle/'ffmpeg-source/ffprobe'
    bridge = oracle/'bridge-build/libzenjpegxs-framework.so'
    cases = [(fmt, depth) for fmt in ['rgb','420','422','444','444a','422a']
             for depth in ([8,10,12] if fmt.endswith('a') else [8,10,12,14])]
    selected = {f'{f}-{d}' for f,d in cases}
    if args.cases:
        requested = set(args.cases.split(','))
        if not requested <= selected:
            raise ValueError('unknown cases: '+str(requested-selected))
        selected = requested
    state = dict(stage='start', pid=os.getpid(), started_utc=datetime.now(timezone.utc).isoformat(),
                 available_cases=[f'{f}-{d}' for f,d in cases], selected_cases=sorted(selected),
                 inputs_sha256={str(p):sha(p) for p in [ffmpeg,ffprobe,bridge,media]},
                 commands=[], completed=[])

    def save():
        state['last_check_utc'] = datetime.now(timezone.utc).isoformat()
        (output/'progress.json').write_text(json.dumps(state,indent=2)+'\n')

    def run(name, command, rust=False):
        state['stage']=name
        state['commands'].append(dict(name=name, argv=[str(x) for x in command], rust=rust))
        save()
        env=os.environ.copy()
        env.pop('LD_PRELOAD',None)
        env.pop('XS_RUST_RECEIPT',None)
        if rust:
            env['LD_PRELOAD']=str(bridge)
            env['XS_RUST_RECEIPT']=str(output/(name+'.receipt.json'))
        with (output/(name+'.log')).open('xb') as log:
            result=subprocess.run([str(x) for x in command],stdout=log,stderr=subprocess.STDOUT,env=env)
        if result.returncode:
            state.update(stage='failed',failed_command=name,exit_code=result.returncode)
            save()
            raise SystemExit(f'{name} failed: {output/(name+".log")}')
        if rust:
            receipt=json.loads((output/(name+'.receipt.json')).read_text())
            if receipt['encode_frames']+receipt['decode_frames'] < 4:
                raise ValueError('missing four real Rust frame calls: '+name)

    def equal(a,b):
        if a.read_bytes()!=b.read_bytes():
            state.update(stage='failed',mismatch=[str(a),str(b)])
            save()
            raise ValueError(f'byte/pixel mismatch: {a} / {b}')

    try:
        for fmt,depth in cases:
            case=f'{fmt}-{depth}'
            if case not in selected:
                continue
            prefix=output/case
            run(case+'-fixture',[media,'fixture',prefix,fmt,depth,64,48,4,4])
            metadata=json.loads(prefix.with_suffix('.json').read_text())
            source=prefix.with_suffix('.jxs')
            expected=prefix.with_suffix('.decoded.raw')
            encoder=['-c:v','libsvtjpegxs','-threads:v','4','-bpp','4','-decomp_h','5',
                     '-decomp_v','2','-slice_height','16','-quantization','0','-coding-signs','0',
                     '-coding-sigf','1','-coding-vpred','0','-coding-raw','1','-cap-compat','0',
                     '-cpu_profile','0','-color_transform','1' if fmt=='rgb' else '0']
            for arm in ['C','Rust']:
                encoded=output/(case+'-'+arm+'.jxs')
                run(case+'-'+arm+'-encode',[ffmpeg,'-nostdin','-hide_banner','-loglevel','error',
                    '-f','rawvideo','-pixel_format',metadata['pixel_format'],'-video_size','64x48',
                    '-framerate','25','-i',prefix.with_suffix('.input.raw'),'-frames:v','4',
                    *encoder,'-f','image2pipe',encoded],arm=='Rust')
                equal(encoded,source)
                decoded=output/(case+'-'+arm+'.raw')
                run(case+'-'+arm+'-decode',[ffmpeg,'-nostdin','-hide_banner','-loglevel','error',
                    '-threads:v','4','-c:v','libsvtjpegxs','-f','jpegxs_pipe','-i',source,
                    '-frames:v','4','-c:v','rawvideo','-pix_fmt',metadata['pixel_format'],
                    '-f','rawvideo',decoded],arm=='Rust')
                equal(decoded,expected)
            for container in ['mp4','mkv','ts']:
                native=output/(case+'-native.'+container)
                run(case+'-native-'+container,[media,'mux',container,source,native,25,1])
                for arm in ['C','Rust']:
                    decoded=output/(case+'-native-'+container+'-'+arm+'.raw')
                    run(case+'-native-'+container+'-'+arm+'-decode', [ffmpeg,'-nostdin','-hide_banner',
                        '-loglevel','error','-threads:v','4','-c:v','libsvtjpegxs','-i',native,
                        '-frames:v','4','-c:v','rawvideo','-pix_fmt',metadata['pixel_format'],
                        '-f','rawvideo',decoded],arm=='Rust')
                    equal(decoded,expected)
                inspection=output/(case+'-native-'+container+'-probe.json')
                with inspection.open('xb') as handle:
                    subprocess.run([str(ffprobe),'-v','error','-show_streams','-show_packets','-of','json',str(native)],
                                   stdout=handle,check=True)
                observed=json.loads(inspection.read_text())
                assert len(observed['streams'])==1 and len(observed['packets'])==4
                stream=observed['streams'][0]
                assert stream['codec_name']=='jpegxs'
                assert (stream['width'],stream['height'])==(64,48)
                assert stream['pix_fmt']==metadata['pixel_format'],(case,container,stream['pix_fmt'])
                external=output/(case+'-ffmpeg.'+container)
                mux_format={'mp4':'mp4','mkv':'matroska','ts':'mpegts'}[container]
                run(case+'-ffmpeg-'+container,[ffmpeg,'-nostdin','-hide_banner','-loglevel','error',
                    '-f','jpegxs_pipe','-framerate','25','-i',source,'-c:v','copy','-f',mux_format,external])
                if container!='ts':
                    recovered=output/(case+'-ffmpeg-'+container+'-native.jxs')
                    run(case+'-ffmpeg-'+container+'-native-demux',[media,'demux',container,external,recovered])
                    equal(recovered,source)
                decoded=output/(case+'-ffmpeg-'+container+'-Rust.raw')
                run(case+'-ffmpeg-'+container+'-Rust-decode',[ffmpeg,'-nostdin','-hide_banner',
                    '-loglevel','error','-threads:v','4','-c:v','libsvtjpegxs','-i',external,
                    '-frames:v','4','-c:v','rawvideo','-pix_fmt',metadata['pixel_format'],
                    '-f','rawvideo',decoded],True)
                equal(decoded,expected)
            state['completed'].append(case)
            save()
    except BaseException as error:
        state['stage']='failed'
        state['failure']=repr(error)
        save()
        raise
    state['stage']='complete'
    state['artifact_sha256']={p.name:sha(p) for p in output.iterdir() if p.is_file() and p.name!='progress.json'}
    save()
    print(json.dumps(dict(stage=state['stage'],completed=state['completed']),indent=2))


if __name__=='__main__':
    main()
