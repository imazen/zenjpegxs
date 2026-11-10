#!/usr/bin/env python3
"""Verify paired zenbench artifacts and retain compact measured results."""
import argparse
import hashlib
import json
from pathlib import Path
import statistics
import platform


def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def main():
    p = argparse.ArgumentParser(__doc__)
    p.add_argument('run', type=Path)
    p.add_argument('output', type=Path)
    a = p.parse_args()
    progress = json.loads((a.run/'progress.json').read_text())
    assert progress['stage'] == 'complete'
    assert len(progress['completed']) == progress['required'] == 16
    measured = {}
    for entry in progress['completed']:
        cell = a.run/entry['name']
        for filename, key in [('result.json','result_sha256'),('stream.jxs','stream_sha256'),('run.log','log_sha256')]:
            assert sha(cell/filename) == entry[key]
        result = json.loads((cell/'result.json').read_text())
        measured[entry['name']] = {}
        for group in result['comparisons']:
            assert group['completed_rounds'] == 30
            assert len(group['samples']) == 30
            clean = sum(s['gate_clean'] for s in group['samples'])
            measured[entry['name']][group['group_name']+'/clean_rounds'] = clean
            for i, bench in enumerate(group['benchmarks']):
                if bench['name'].endswith('reuse-output'):
                    samples = [s['elapsed_ns'][i]/s['iterations'] for s in group['samples']]
                    measured[entry['name']][group['group_name']+'/'+bench['name']] = dict(
                        mean_ms=statistics.mean(samples)/1e6, median_ms=statistics.median(samples)/1e6)
    rows=[]
    for pair in range(2):
        for image in ['1003','8201']:
            for threads in [1,4]:
                before=measured[f'p{pair}-{image}-t{threads}-before']
                after=measured[f'p{pair}-{image}-t{threads}-after']
                qualified = {stage: before[stage+'/clean_rounds'] == after[stage+'/clean_rounds'] == 30 for stage in ['encode','decode']}
                rows.append(dict(pair=pair,image=image,threads=threads,before=before,after=after,
                    qualified=qualified,
                    rust_speedup={stage: before[stage+'/Rust/reuse-output']['mean_ms']/after[stage+'/Rust/reuse-output']['mean_ms'] if qualified[stage] else None for stage in ['encode','decode']}))
    mode = progress.get('quantizer', 'uniform')
    summary=dict(scope=f'Repeated warm RGB8 photo 1003 at 1024x768 and screen 8201 at 1920x1080; {mode} LowLatency/RCT, one/four physical cores; two paired launches with reversed binary order. Lossy modes use 4 bpp; lossless size is content-dependent. Pinned C 0.10 correctness oracle, not current upstream main. No changing-video or network latency claim.',
                 progress=progress,rows=rows,host=platform.node(),
                 artifacts=str(a.run.resolve()), measured_cells=16,
                 qualified_stage_pairs=sum(sum(r['qualified'].values()) for r in rows), required_stage_pairs=16,
                 qualification='A stage pair qualifies only when all 30 rounds in both binaries are gate_clean. Unqualified raw means are retained for audit; no speedup is claimed for them.')
    a.output.write_text(json.dumps(summary,indent=2)+'\n')
    print(json.dumps([dict(pair=r['pair'],image=r['image'],threads=r['threads'],speedup=r['rust_speedup']) for r in rows],indent=2))


if __name__ == '__main__':
    main()
