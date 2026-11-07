#!/usr/bin/env python3
"""Descriptive fixed-set ratios; no population confidence interval is implied."""
import argparse, collections, csv, hashlib, json, math, pathlib
from performance_protocol import read_protocol
p=argparse.ArgumentParser();p.add_argument('run',type=pathlib.Path);p.add_argument('output',type=pathlib.Path);a=p.parse_args()
plan=json.load((a.run/'plan.json').open());cells=[];missing=[]
ownership=read_protocol(a.run)
rust_encode_arm='Rust/reuse-output' if ownership=='only' else 'Rust/owned-output'
for c in plan:
 r=c['input'];name=f"{r['id']}-{r['width']}x{r['height']}-b{c['bpp']}-p{c['profile']}-t{c['threads']}"
 path=a.run/name/'result.json'
 if not path.exists():missing.append(name);continue
 x=json.load(path.open());record=dict(id=r['id'],content=r['class'],width=int(r['width']),height=int(r['height']),edge=int(r['long_edge']),bpp=c['bpp'],profile=c['profile'],threads=c['threads'],unreliable=x['unreliable'],incomplete=x['incomplete'])
 for group in x['comparisons']:
  means={b['name']:b['summary']['mean'] for b in group['benchmarks']};medians={b['name']:b['summary']['median'] for b in group['benchmarks']}
  if group['group_name']=='encode':
   record.update(encode_c_ns=means['C/reuse-output'],encode_c_owned_ns=means['C/owned-output'],encode_rust_ns=means[rust_encode_arm],encode_ratio=means['C/reuse-output']/means[rust_encode_arm],encode_owned_ratio=means['C/owned-output']/means[rust_encode_arm],encode_median_ratio=medians['C/reuse-output']/medians[rust_encode_arm])
  else:record.update(decode_c_ns=means['C/reuse-output'],decode_rust_ns=means['Rust/reuse-output'],decode_ratio=means['C/reuse-output']/means['Rust/reuse-output'],decode_median_ratio=medians['C/reuse-output']/medians['Rust/reuse-output'])
 cells.append(record)
def gm(xs):return math.exp(sum(map(math.log,xs))/len(xs))
def summary(rows):
 return dict(cells=len(rows),encode=gm([c['encode_ratio'] for c in rows]),encode_owned=gm([c['encode_owned_ratio'] for c in rows]),decode=gm([c['decode_ratio'] for c in rows]),encode_median=gm([c['encode_median_ratio'] for c in rows]),decode_median=gm([c['decode_median_ratio'] for c in rows]),encode_wins=sum(c['encode_ratio']>1 for c in rows),decode_wins=sum(c['decode_ratio']>1 for c in rows))
report={'ratio_definition':'C time / Rust time; >1 means Rust faster. Geometric mean, equal weight per configuration.','rust_encode_arm':rust_encode_arm,'ownership_protocol':ownership,'completed':len(cells),'required':len(plan),'missing':missing,'unreliable':sum(c['unreliable'] for c in cells),'incomplete':sum(c['incomplete'] for c in cells),'all':summary(cells) if cells else {},'groups':{}}
for keys in [('edge','threads'),('profile','threads'),('content','threads'),('bpp','threads'),('threads',),('edge',)]:
 groups=collections.defaultdict(list)
 for c in cells:groups[tuple(c[k] for k in keys)].append(c)
 for key,rows in groups.items():report['groups'][','.join(f'{k}={v}' for k,v in zip(keys,key))]=summary(rows)
a.output.mkdir(parents=True,exist_ok=True)
assert not (a.output/'summary.json').exists() and not (a.output/'cells.tsv').exists(),'Preserve earlier analysis; choose a fresh output'
(a.output/'summary.json').write_text(json.dumps(report,indent=2)+'\n')
with (a.output/'cells.tsv').open('w') as f:
 if cells:
  w=csv.DictWriter(f,fieldnames=list(cells[0]),delimiter='\t');w.writeheader();w.writerows(cells)
print(json.dumps({k:v for k,v in report.items() if k not in ['missing','groups']},indent=2))
for k,v in report['groups'].items():
 if k.startswith('edge=') and ',threads=' in k:print(k,json.dumps(v))
