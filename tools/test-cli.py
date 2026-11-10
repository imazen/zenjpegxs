#!/usr/bin/env python3
"""Run real CLI processes against frozen C fixtures and optional C applications.

All files are mandatory; select the intended corpus explicitly. The output
must be a fresh directory. No subprocess output or generated media enters git.
"""
import argparse
from decimal import Decimal
import hashlib
import json
from pathlib import Path
import re
import platform
import subprocess


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('encoder', type=Path)
    ap.add_argument('decoder', type=Path)
    ap.add_argument('fixtures', type=Path)
    ap.add_argument('output', type=Path)
    ap.add_argument('--c-encoder', type=Path)
    ap.add_argument('--c-decoder', type=Path)
    ap.add_argument('--reference', type=Path, help='Pinned C source for registered-option drift checks')
    a = ap.parse_args()
    assert bool(a.c_encoder) == bool(a.c_decoder), 'provide both C apps or neither'
    a.output.mkdir(parents=True, exist_ok=False)
    result = {'stage': 'running', 'completed_fixture_sets': 0, 'required_fixture_sets': 38,
              'commands': 0, 'encoder_comparisons': 0, 'decoder_comparisons': 0,
              'frozen_stream_comparisons': 0, 'negative_cases': 0, 'cases': [],
              'binary_sha256': {str(p): digest(p) for p in [a.encoder, a.decoder, a.c_encoder, a.c_decoder] if p}}
    def save():
        (a.output/'progress.json').write_text(json.dumps(result, indent=2)+'\n')
    def run(binary, args, name, success=True):
        result['commands'] += 1
        p = subprocess.run([str(binary.resolve()), *map(str, args)], capture_output=True, timeout=60)
        (a.output/(name+'.stdout')).write_bytes(p.stdout)
        (a.output/(name+'.stderr')).write_bytes(p.stderr)
        assert (p.returncode == 0) == success, f'{name}: exit {p.returncode}; see captured logs'
        return p
    try:
        for enc, binary in [(True, a.encoder), (False, a.decoder)]:
            help_text = run(binary, ['--help'], 'enc-help' if enc else 'dec-help').stdout.decode()
            if a.reference:
                p = a.reference/'Source/App'/('EncApp/EncAppConfig.c' if enc else 'DecApp/DecParamParser.c')
                source = p.read_text(encoding='utf-8-sig')
                defines = dict(re.findall(r'^#define\s+(\w+)\s+"([^"]+)"', source, re.M))
                table = source.split('ConfigEntry config_entry[] = {',1)[1].split('// clang-format on',1)[0]
                options = [defines[k] for k in re.findall(r'^\s*\{\w+,\s*(\w+),',table,re.M) if k in defines]+['--help']
                actual = re.findall(r'^  (--?\S+)\s', help_text, re.M)
                assert set(actual) == set(options)|{'--version'}, (options,actual)
            run(binary, ['--unknown-option','1'], 'enc-unknown' if enc else 'dec-unknown',False)
            result['negative_cases'] += 1
        formats={2:('yuv420',[1,2,2],[1,2,2]),3:('yuv422',[1,2,2],[1,1,1]),4:('yuv444',[1]*3,[1]*3),5:('yuva444',[1]*4,[1]*4),7:('yuva422',[1,2,2,1],[1]*4),8:('rgb',[1]*3,[1]*3),9:('rgba',[1]*4,[1]*4),21:('rgbp',[1],[1])}
        fixtures=sorted(a.fixtures.iterdir())
        assert len(fixtures)==38, f'expected explicitly selected 38-fixture smoke corpus, got {len(fixtures)}'
        encode_args={}
        for fixture in fixtures:
            name=fixture.name
            v=list(map(int,(fixture/'config.txt').read_text().split()))
            strides=list(map(int,(fixture/'strides.txt').read_text().split()))
            fmt,sx,sy=formats[v[3]]
            size=1 if v[2]<=8 else 2
            packed=fmt=='rgbp'
            raw=bytearray()
            for c in range(len(sx)):
                plane=(fixture/f'input{c}.raw').read_bytes()
                width=v[0]//sx[c]*(3 if packed else 1)
                height=v[1]//sy[c]
                assert len(plane)>=((height-1)*strides[c]+width)*size
                for row in range(height):
                    start=row*strides[c]*size
                    raw.extend(plane[start:start+width*size])
            raw_path=a.output/(name+'.raw');raw_path.write_bytes(raw)
            bpp=format(Decimal(v[4])/v[5],'f')
            base=['-i',raw_path,'-w',v[0],'-h',v[1],'--colour-format',fmt,'--input-depth',v[2],
                  '--bpp',bpp,'--decomp_v',v[6],'--decomp_h',v[7],'--slice-height',v[8],
                  '--quantization',v[9],'--rc',v[10],'--coding-signs',v[11],'--coding-sigf',v[12],
                  '--coding-vpred',v[13],'--coding-raw',int(not v[14]),'--cap-compat',v[15],
                  '--lossless',v[16],'--input-msb-aligned',v[17],'--color-transform',v[18],
                  '--profile','latency' if v[19]==0 else 'cpu','--stream-profile',hex(v[22]),
                  '--stream-level',hex(v[23]),'-v',0,'--no-progress',1]
            encode_args[name]=base
            golden=fixture/'stream.jxs'
            if a.c_encoder:
                c_stream=a.output/(name+'-c.jxs')
                run(a.c_encoder,[*base,'-b',c_stream,'--lp',1,'--asm','max','--packetization-mode',v[21]],name+'-c-enc')
                assert c_stream.read_bytes()==golden.read_bytes(), f'{name}: C CLI/frozen stream mismatch'
                result['frozen_stream_comparisons'] += 1
            for packet in ([0] if v[16] else [0,1]):
                for workers,asm in [(1,'max'),(4,'c')]:
                    out=a.output/f'{name}-r-p{packet}-t{workers}.jxs'
                    run(a.encoder,[*base,'-b',out,'--lp',workers,'--asm',asm,'--packetization-mode',packet],f'{name}-r-enc-p{packet}-t{workers}')
                    assert out.read_bytes()==golden.read_bytes(), f'{name}: Rust encoder/frozen C stream mismatch p={packet} t={workers}'
                    result['encoder_comparisons'] += 1
            # C decoder is the independent pixel oracle. Fixture files already
            # enumerate the valid proxy/MSB combinations; missing goldens fail.
            max_proxy=v[6]-(1 if v[3]==2 else 0)
            for proxy in range(max_proxy+1):
                for msb in [0,1]:
                    for c in range(len(sx) if not packed else 3):
                        assert (fixture/f'pixels-{proxy}-{msb}-{c}.raw').is_file()
                    c_pixels=None
                    for packet in [0,1]:
                        suffix=f'{name}-d-p{packet}-proxy{proxy}-msb{msb}'
                        dargs=['-i',golden,'--proxy-mode',proxy,'--output-msb-aligned',msb,'--packetization-mode',packet,'--lp',4,'-v',0]
                        if a.c_decoder:
                            c_out=a.output/(suffix+'-c.raw')
                            run(a.c_decoder,[*dargs,'-o',c_out,'--asm','max'],suffix+'-c')
                            expected=c_out.read_bytes()
                            if packet==0:c_pixels=expected
                            # Preserve any C frame/packet distinction in the
                            # report rather than treating one as a substitute.
                        else:
                            expected=None
                        out=a.output/(suffix+'-r.raw')
                        run(a.decoder,[*dargs,'-o',out,'--asm','max'],suffix+'-r')
                        if expected is not None:
                            assert out.read_bytes()==expected, f'{suffix}: Rust/C decoded pixels differ'
                            result['decoder_comparisons'] += 1
                        else:
                            # Native replay uses independently captured C CLI
                            # pixels shipped beside this input corpus.
                            oracle=a.fixtures.parent/'cli-pixels'/(suffix+'.raw')
                            assert out.read_bytes()==oracle.read_bytes(), f'{suffix}: native pixels differ from C CLI oracle'
                            result['decoder_comparisons'] += 1
                        if a.c_decoder:
                            oracle=a.output/'cli-pixels'/(suffix+'.raw');oracle.parent.mkdir(exist_ok=True)
                            oracle.write_bytes(expected)
            result['cases'].append({'name':name,'input_sha256':digest(raw_path),'stream_sha256':digest(golden)})
            result['completed_fixture_sets'] += 1
            save();print(f'PASS {name} ({result["completed_fixture_sets"]}/38)',flush=True)
        # Every advertised CPU-ceiling spelling is exercised in a fresh
        # process. ARM NEON is an explicit rejection on non-ARM hosts.
        cpu_base=encode_args['rgb-rct']
        cpu_golden=(a.fixtures/'rgb-rct'/'stream.jxs').read_bytes()
        aliases=['c','mmx','sse','sse2','sse3','ssse3','sse4_1','sse4_2','avx','avx2','avx512','max',*[str(n) for n in range(12)],'neon']
        for value in aliases:
            supported=value!='neon' or platform.machine().lower() in ['aarch64','arm64']
            out=a.output/('asm-'+value+'.jxs')
            run(a.encoder,[*cpu_base,'-b',out,'--asm',value,'--lp',1],'asm-'+value,supported)
            if supported:
                assert out.read_bytes()==cpu_golden
            result.setdefault('cpu_ceiling_controls',[]).append({'value':value,'accepted':supported})
        # Check the actual zero-means-one CLI policy through its diagnostic.
        worker_args=cpu_base.copy();worker_args[worker_args.index('-v')+1]=2
        worker=run(a.encoder,[*worker_args,'--lp',0], 'worker-zero')
        assert b'worker budget 1' in worker.stderr
        # Changed-content multi-frame state, explicit replay and pacing.
        first,second='v2-content0','v2-content1'
        assert (a.fixtures/first/'config.txt').read_bytes()==(a.fixtures/second/'config.txt').read_bytes()
        multi_input=a.output/'multi-input.raw'
        multi_input.write_bytes((a.output/(first+'.raw')).read_bytes()+(a.output/(second+'.raw')).read_bytes())
        base=encode_args[first].copy();base[1]=multi_input
        expected=(a.fixtures/first/'stream.jxs').read_bytes()+(a.fixtures/second/'stream.jxs').read_bytes()+(a.fixtures/first/'stream.jxs').read_bytes()
        for label,binary in [('r',a.encoder),('c',a.c_encoder)]:
            if binary is None: continue  # Caller selected native replay without C apps.
            stream=a.output/('multi-'+label+'.jxs')
            run(binary,[*base,'-b',stream,'-n',3,'--limit-fps',240,'--lp',4], 'multi-enc-'+label)
            assert stream.read_bytes()==expected
            result['encoder_comparisons'] += 1
        stream=a.output/'multi-r.jxs'
        for packet in [0,1]:
            raw_expected=None
            for label,binary in [('c',a.c_decoder),('r',a.decoder)]:
                if binary is None: continue
                out=a.output/f'multi-{label}-p{packet}.raw'
                run(binary,['-i',stream,'-o',out,'-n',5,'--packetization-mode',packet,'--lp',4,'-v',0],f'multi-dec-{label}-p{packet}')
                if label=='c': raw_expected=out.read_bytes()
                else:
                    if raw_expected is None: raw_expected=(a.fixtures.parent/'cli-pixels'/f'multi-p{packet}.raw').read_bytes()
                    assert out.read_bytes()==raw_expected
                    result['decoder_comparisons'] += 1
            if a.c_decoder: (a.output/'cli-pixels'/f'multi-p{packet}.raw').write_bytes(raw_expected)
        prefix=a.output/'prefixed.jxs';prefix.write_bytes(b'prefix-before-jpeg-xs'+stream.read_bytes())
        for label,binary in [('c',a.c_decoder),('r',a.decoder)]:
            if binary is None:continue
            out=a.output/f'found-{label}.raw'
            run(binary,['-i',prefix,'-o',out,'--find-bitstream-header','--force-decode',1,'-v',0],f'header-search-{label}')
        oracle=(a.output/'found-c.raw').read_bytes() if a.c_decoder else (a.fixtures.parent/'cli-pixels'/'header-search.raw').read_bytes()
        assert (a.output/'found-r.raw').read_bytes()==oracle
        result['decoder_comparisons'] += 1
        if a.c_decoder:(a.output/'cli-pixels'/'header-search.raw').write_bytes(oracle)
        for index,extra in enumerate([['-w',64],['--not-an-option',1],['--stream-profile','bad-profile'],['--stream-level','bad-level'],['--profile','invalid'],['--bpp','not-a-number'],['--coding-raw']]):
            for label,binary in [('r',a.encoder),('c',a.c_encoder)]:
                if binary is None: continue
                negative=base.copy()
                if index>=2:
                    at=negative.index(extra[0]);del negative[at:at+2]
                run(binary,[*negative,*extra],f'negative-enc-{index}-{label}',False)
                result['negative_cases'] += 1
        result['stage']='complete';save()
    except Exception as e:
        result['stage']='failed';result['failure']=str(e);save();raise
    print(json.dumps({k:v for k,v in result.items() if k not in ['cases','binary_sha256']},indent=2))


if __name__=='__main__':
    main()
