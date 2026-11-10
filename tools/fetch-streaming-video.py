#!/usr/bin/env python3
"""Preserve a complete-frame prefix of the public Xiph touchdown Y4M source.

This is a benchmark input, not a replacement for frozen SDK sample hashes.
The benchmark uses the y4m crate to parse and require every requested frame.
"""
import argparse
from datetime import datetime,timezone
import hashlib
import json
import os
from pathlib import Path
import urllib.request

URL='https://media.xiph.org/video/derf/y4m/touchdown_pass_1080p.y4m'


def main():
    parser=argparse.ArgumentParser(__doc__)
    parser.add_argument('output',type=Path)
    parser.add_argument('--frames',type=int,default=60)
    args=parser.parse_args()
    assert args.frames>1
    output=args.output.resolve();output.mkdir(parents=True,exist_ok=False)
    with urllib.request.urlopen(urllib.request.Request(URL,headers={'Range':'bytes=0-255'}),timeout=60) as response:
        assert response.status==206,'server must honor bounded range requests'
        probe=response.read(256)
    end=probe.index(b'\n')+1
    header=probe[:end]
    assert header.startswith(b'YUV4MPEG2 ') and all(x in header.split() for x in [b'W1920',b'H1080',b'C422'])
    assert probe[end:end+6]==b'FRAME\n'
    # This frozen public source has untagged FRAME lines and native YUV4228.
    # A changed source must fail these assumptions or the real Y4M decoder.
    length=end+args.frames*(6+1920*1080*2)
    meta=dict(stage='download',pid=os.getpid(),started_utc=datetime.now(timezone.utc).isoformat(),
              url=URL,header=header.decode().strip(),frames=args.frames,requested_bytes=length,completed_bytes=0)
    def save():
        meta['last_check_utc']=datetime.now(timezone.utc).isoformat()
        (output/'progress.json').write_text(json.dumps(meta,indent=2)+'\n')
    save();digest=hashlib.sha256()
    path=output/f'touchdown-first-{args.frames}.y4m'
    request=urllib.request.Request(URL,headers={'Range':f'bytes=0-{length-1}'})
    try:
        with urllib.request.urlopen(request,timeout=60) as response,path.open('xb') as target:
            assert response.status==206
            assert response.headers['Content-Range'].startswith(f'bytes 0-{length-1}/')
            remaining=length
            while remaining:
                chunk=response.read(min(1024*1024,remaining))
                if not chunk:raise EOFError('incomplete public video prefix')
                target.write(chunk);digest.update(chunk);remaining-=len(chunk)
                meta['completed_bytes']=length-remaining;save()
        meta.update(stage='complete',sha256=digest.hexdigest(),file=path.name)
    except BaseException as error:
        meta.update(stage='failed',failure=repr(error));raise
    finally:save()
    print(json.dumps(meta,indent=2))


if __name__=='__main__':main()
