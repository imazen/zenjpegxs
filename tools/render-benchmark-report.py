#!/usr/bin/env python3
"""Render the audited i270 receipt as a standalone HTML report (no new timings).

Requires matplotlib. The source receipt is authoritative; qualification counts,
measured dates, C baseline and limitations stay visible beside the plot.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path
import re
import matplotlib
matplotlib.use('svg')
import matplotlib.pyplot as plt


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('receipt',type=Path)
    ap.add_argument('output',type=Path)
    ap.add_argument('--preview',type=Path,help='Optional local PNG preview, kept outside git')
    args=ap.parse_args()
    data=json.loads(args.receipt.read_text())
    assert data['configurations']==468 and data['rounds_per_arm']==30
    plt.rcParams.update({'font.family':'DejaVu Sans','font.size':10,'svg.fonttype':'none','svg.hashsalt':'jpegxs-i270-20261109','axes.spines.top':False,'axes.spines.right':False,'axes.spines.left':False,'axes.edgecolor':'#cbd5e1','text.color':'#18334a','axes.labelcolor':'#41546a','xtick.color':'#64748b','ytick.color':'#18334a'})
    fig,axes=plt.subplots(1,2,figsize=(10.2,3.5),layout='constrained')
    rust,c='#0f766e','#94a3b8'
    for ax,stage,title in zip(axes,['encode','decode'],['Encode','Decode']):
        groups=[data['groups'][f't{n}/{stage}/native-capped-4096'] for n in [1,4]]
        ax.set_axisbelow(True);ax.grid(axis='x',alpha=.18)
        for y,g in enumerate(groups):
            ax.barh(y+.17,g['c_mpps'],height=.28,color=c,label='C' if y==0 else None)
            ax.barh(y-.17,g['rust_mpps'],height=.28,color=rust,label='Rust' if y==0 else None)
            for offset,key in [(.17,'c_mpps'),(-.17,'rust_mpps')]:
                ax.text(g[key]+12,y+offset,f"{g[key]:.1f}",va='center',fontsize=10)
        ax.set_yticks([0,1],['1 P-core','4 P-cores']);ax.invert_yaxis()
        ax.set_xlim(0,920);ax.set_xticks([0,200,400,600,800]);ax.tick_params(axis='y',length=0)
        ax.set_xlabel('Megapixels per second · higher is faster');ax.set_title(title,loc='left',fontweight='bold',fontsize=13,pad=16)
    axes[0].legend(loc='lower right',frameon=False,ncols=2)
    out=io.StringIO();fig.savefig(out,format='svg',metadata={'Date':None,'Creator':'jpegxs benchmark receipt renderer'})
    if args.preview: fig.savefig(args.preview,format='png',dpi=130)
    plt.close(fig)
    svg=out.getvalue();svg=svg[svg.index('<svg'):];svg=re.sub(r'<!--.*?-->','',svg,flags=re.S);svg=re.sub(r'>\s+<','><',svg)
    rows=[]
    for scope,label in [('native-capped-4096','Largest geometry per source'),('all-sizes','All prepared sizes')]:
        for threads in [1,4]:
            for stage in ['encode','decode']:
                g=data['groups'][f't{threads}/{stage}/{scope}']
                assert 0 < g['qualified'] <= g['selected']
                rows.append(f"<tr><td>{label}</td><td>{threads}</td><td>{stage.title()}</td><td>{g['rust_mpps']:.1f}</td><td>{g['c_mpps']:.1f}</td><td>{g['rust_c_time_ratio']:.3f}</td><td>{g['qualified']}/{g['selected']}</td></tr>")
    body='''<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>jpegxs · i270 frame calls</title><style>
:root{color-scheme:light;font:15px/1.55 system-ui,sans-serif;color:#18334a;background:#f3f6fa}body{max-width:1080px;margin:40px auto;padding:0 22px}header{margin-bottom:24px}.eyebrow{font-size:12px;letter-spacing:.13em;text-transform:uppercase;color:#0f766e;font-weight:700}h1{font-size:34px;line-height:1.15;margin:10px 0}h2{font-size:20px;margin-top:0}.sub{color:#52677c;max-width:850px}.panel{background:white;border:1px solid #dce4ed;border-radius:14px;padding:24px;margin:18px 0;box-shadow:0 4px 20px #102f4610}.callout{border-left:4px solid #d19b34;padding:12px 16px;background:#fff9eb;border-radius:5px}.chips{display:flex;flex-wrap:wrap;gap:8px;margin:18px 0}.chips span{background:#e6f0ef;color:#245c57;border-radius:20px;padding:5px 12px;font-size:13px}.plot svg{display:block;width:100%;height:auto}.caption,footer{color:#52677c;font-size:13px}table{width:100%;border-collapse:collapse;font-variant-numeric:tabular-nums;font-size:13px}th{text-align:left;background:#f4f7fa}td,th{padding:10px;border-bottom:1px solid #e5eaf0}td:nth-child(n+4){text-align:right}a{color:#0f766e}details summary{cursor:pointer;font-weight:600}.scroll{overflow:auto}code{overflow-wrap:anywhere}@media(max-width:640px){body{margin:24px auto;padding:0 12px}h1{font-size:27px}.panel{padding:16px}}
</style><header><div class="eyebrow">jpegxs · measured 9 November 2026</div><h1>JPEG XS frame calls on i270</h1><p class="sub">Rust and SVT-JPEG-XS C on the same Intel Core Ultra 7 270K Plus. Reusable buffers, runtime dispatch, one or four physical P-cores. This report presents an existing audited measurement; it does not add new timings.</p><div class="chips"><span>12 real images</span><span>47 geometries</span><span>468 byte/pixel checks passed</span><span>30 rounds per arm</span></div></header>
<section class="panel"><h2>Largest prepared image from each source</h2><p class="sub">Original dimensions capped at a 4096-pixel long edge, with even dimensions and no upscaling. The geometries vary by source; these are not fixed 1080p or 4K video rates. Values are geometric means over the same qualified configurations on both sides.</p><div class="plot">PLOT</div><p class="caption">Encode: 66/72 qualified stages at one core and 68/72 at four cores. Decode: 71/72 and 70/72. Single-core calls remain slower in this set; four-core results reflect different worker pipelines.</p></section>
<section class="panel"><h2>Values and qualification</h2><div class="scroll"><table><thead><tr><th>Scope</th><th>P-cores</th><th>Stage</th><th>Rust MP/s</th><th>C MP/s</th><th>Rust/C time</th><th>Qualified</th></tr></thead><tbody>ROWS</tbody></table></div><p class="caption">Rust/C elapsed-time ratios below 1 favor Rust. All-size means include smaller images; they are not interchangeable with the largest-image means above.</p><details><summary>How stages qualify</summary><p>Every one of a stage’s 30 rounds must be marked gate_clean. Overall, 913/936 stages qualify; the other 23 remain in the original receipt and artifacts. Qualification is based on load, not speed. These are descriptive fixed-set means, without a population confidence interval.</p></details></section>
<section class="panel"><h2>What this comparison covers</h2><p>C is SVT-JPEG-XS 0.10 plus three explicit reconstruction corrections, with NATIVE=OFF and LTO=OFF. Rust uses thin LTO and runtime dispatch, without target-cpu=native. Both reuse output buffers. The input is RGB8 at 2/4/8 bpp, two presets, and H5/V2; tiny images use 8 bpp only.</p><div class="callout"><strong>Historical binary, explicit limits.</strong> The timing binary precedes the package rename, stable SIMD dependency update and later explicit C wrapping flag. Current-build timing has not been remeasured. These frame-call results do not establish streaming deadlines, network/display latency, subsampled/high-depth video rates or performance against current C main.</div><p class="caption">Original benchmark resource receipt: rc=0, 1760s, peak RSS 0.85 GiB. Artifact/input audit: rc=0, peak RSS 0.06 GiB. These are recorded run scopes, not isolated codec memory.</p></section>
<footer><p><a href="../i270_frame_calls_2026-11-09.md">Full measurement notes</a> · <a href="../i270_frame_calls_2026-11-09.json">Source receipt</a> · <a href="../README.md">Protocol and other cohorts</a></p><p>Source JSON SHA-256: <code>DIGEST</code>. Regenerate with <code>tools/render-benchmark-report.py</code>. No original samples or timing groups were discarded to make this view.</p></footer></html>'''
    body=body.replace('PLOT',svg).replace('ROWS',''.join(rows)).replace('DIGEST',hashlib.sha256(args.receipt.read_bytes()).hexdigest())
    body='\n'.join(line.rstrip() for line in body.splitlines())+'\n'
    args.output.parent.mkdir(parents=True,exist_ok=True);args.output.write_text(body)
    assert args.output.stat().st_size < 30_000, 'Keep generated report below the repository data-size gate'
    print(f'Wrote {args.output} ({args.output.stat().st_size} bytes)')


if __name__=='__main__':main()
