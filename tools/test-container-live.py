#!/usr/bin/env python3
"""Require one complete frame through live mux/demux pipes before the next input.

Both input pipes remain open at each assertion. Independent C ffprobe and decoder
then inspect every captured prefix. This is a buffering/correctness control,
not a codec or network latency benchmark.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import selectors
import subprocess
import time


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('media', type=Path)
    parser.add_argument('oracle', type=Path)
    parser.add_argument('fixture', type=Path, help='Prefix produced by the fixture subcommand')
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    media, oracle, fixture, output = [p.resolve() for p in
                                     [args.media, args.oracle, args.fixture, args.output]]
    output.mkdir(parents=True, exist_ok=False)
    ffmpeg, ffprobe = oracle/'ffmpeg-source/ffmpeg', oracle/'ffmpeg-source/ffprobe'
    raw = fixture.with_suffix('.jxs').read_bytes()
    pixels = fixture.with_suffix('.decoded.raw').read_bytes()
    metadata = json.loads(fixture.with_suffix('.json').read_text())
    # These generated fixtures are four fixed-rate, changed/repeated frames.
    assert len(raw) % 4 == 0 and len(pixels) % 4 == 0
    frame_bytes, pixel_bytes = len(raw)//4, len(pixels)//4
    state = dict(stage='start', pid=os.getpid(), started_utc=datetime.now(timezone.utc).isoformat(),
                 binary_sha256={p.name:sha(p) for p in [media,ffmpeg,ffprobe]},
                 input_sha256=sha(fixture.with_suffix('.jxs')), completed=[], commands=[])

    def save():
        state['last_check_utc'] = datetime.now(timezone.utc).isoformat()
        (output/'progress.json').write_text(json.dumps(state,indent=2)+'\n')

    env = os.environ.copy()
    env.pop('LD_PRELOAD', None)
    env.pop('XS_RUST_RECEIPT', None)
    children = []
    try:
        for container in ['mp4','mkv']:
            state['stage'] = container
            save()
            with (output/(container+'-mux.log')).open('xb') as ml, \
                 (output/(container+'-demux.log')).open('xb') as dl:
                mux_cmd = [str(media),'mux',container,'-','-','25','1']
                demux_cmd = [str(media),'demux',container,'-','-']
                state['commands'] += [mux_cmd,demux_cmd]
                mux = subprocess.Popen(mux_cmd,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=ml)
                demux = subprocess.Popen(demux_cmd,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=dl)
                children += [mux,demux]
                captured, recovered = bytearray(), bytearray()
                selector = selectors.DefaultSelector()
                selector.register(mux.stdout,selectors.EVENT_READ,'mux')
                selector.register(demux.stdout,selectors.EVENT_READ,'demux')
                for ordinal in range(4):
                    mux.stdin.write(raw[ordinal*frame_bytes:(ordinal+1)*frame_bytes])
                    mux.stdin.flush()
                    deadline = time.monotonic()+10
                    required = (ordinal+1)*frame_bytes
                    while len(recovered)<required:
                        remaining = deadline-time.monotonic()
                        if remaining<=0:
                            raise TimeoutError(f'{container} held frame {ordinal} with pipes still open')
                        events = selector.select(remaining)
                        if not events:
                            continue
                        for key,_ in events:
                            chunk = os.read(key.fileobj.fileno(),65536)
                            if not chunk:
                                raise RuntimeError(f'{container} unexpected {key.data} EOF')
                            if key.data=='mux':
                                captured.extend(chunk)
                                demux.stdin.write(chunk)
                                demux.stdin.flush()
                            else:
                                recovered.extend(chunk)
                    assert recovered == raw[:required]
                    assert mux.poll() is None and demux.poll() is None
                    prefix = output/f'{container}-prefix-{ordinal+1}.{container}'
                    prefix.write_bytes(captured)
                    command = [str(ffprobe),'-v','error','-show_packets','-show_streams','-of','json',str(prefix)]
                    state['commands'].append(command)
                    with (output/f'{container}-probe-{ordinal+1}.json').open('xb') as probe:
                        subprocess.run(command,stdout=probe,stderr=subprocess.PIPE,check=True,env=env,timeout=10)
                    inspection=json.loads((output/f'{container}-probe-{ordinal+1}.json').read_text())
                    assert len(inspection['packets'])==ordinal+1
                    assert inspection['streams'][0]['codec_name']=='jpegxs'
                    decoded=output/f'{container}-prefix-{ordinal+1}.raw'
                    command=[str(ffmpeg),'-nostdin','-v','error','-c:v','libsvtjpegxs','-i',str(prefix),
                             '-c:v','rawvideo','-pix_fmt',metadata['pixel_format'],'-f','rawvideo',str(decoded)]
                    state['commands'].append(command)
                    with (output/f'{container}-decode-{ordinal+1}.log').open('xb') as log:
                        subprocess.run(command,stdout=log,stderr=subprocess.STDOUT,check=True,env=env,timeout=10)
                    assert decoded.read_bytes()==pixels[:(ordinal+1)*pixel_bytes]
                    state['completed'].append(f'{container}-frame-{ordinal+1}')
                    save()
                mux.stdin.close()
                # All media bytes are already published. Forward any final tail.
                tail=mux.stdout.read()
                demux.stdin.write(tail)
                demux.stdin.close()
                assert demux.stdout.read()==b''
                assert mux.wait(timeout=10)==0 and demux.wait(timeout=10)==0
                selector.close()
        state['stage']='complete'
    except BaseException as error:
        state.update(stage='failed',failure=repr(error))
        raise
    finally:
        if 'captured' in locals():
            (output/(container+'-captured.bin')).write_bytes(captured)
            state['last_live_bytes'] = dict(container=container, muxed=len(captured),
                                           recovered=len(recovered))
        for child in children:
            if child.poll() is None:
                child.terminate()
                child.wait(timeout=10)
        save()
    print(json.dumps(dict(stage=state['stage'],completed=state['completed']),indent=2))


if __name__=='__main__':
    main()
