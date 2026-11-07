#!/usr/bin/env python3
"""Read artifact progress and verify the recorded driver and current child."""
import argparse, csv, hashlib, json, pathlib
from performance_protocol import arms, read_protocol, verify
p=argparse.ArgumentParser();p.add_argument('run',type=pathlib.Path);p.add_argument('--verify-artifacts',action='store_true');p.add_argument('--verify-inputs',action='store_true');p.add_argument('--input-root',type=pathlib.Path);a=p.parse_args()
x=json.load((a.run/'progress.json').open());print(json.dumps(x))
pid=x['pid'];proc=pathlib.Path(f'/proc/{pid}')
if x['stage']=='running':
 assert proc.exists(),'Recorded driver has exited while progress still says running'
 assert 'run-performance' in (proc/'cmdline').read_text(),'Driver PID was reused'
 children=(proc/f'task/{pid}/children').read_text().split()
 for child in children:
  child_proc=pathlib.Path(f'/proc/{child}')
  try: command=(child_proc/'cmdline').read_bytes().replace(b'\0',b' ').decode()
  except FileNotFoundError: continue  # A frame process can finish during this read-only audit.
  print('child',child,command)
files=list(a.run.glob('*/result.json'));data=[json.load(p.open()) for p in files]
print(json.dumps(dict(results=len(data),unreliable=sum(x['unreliable'] for x in data),incomplete=sum(x['incomplete'] for x in data))))

if a.verify_artifacts:
 reuse=read_protocol(a.run)
 assert x['stage']=='complete','Artifact audit requires a complete run'
 plan=json.load((a.run/'plan.json').open())
 assert len(files)==len(plan)==x['completed']==x['required']
 expected=set();streams={};budgets={}
 for c in plan:
  r=c['input'];name="{}-{}x{}-b{}-p{}-t{}".format(r['id'],r['width'],r['height'],c['bpp'],c['profile'],c['threads']);expected.add(name)
  d=a.run/name;hashes=json.load((d/'sha256.json').open())
  assert set(hashes)=={'result.json','stream.jxs'}
  key=(r['path'],c['bpp'],c['profile'])
  assert streams.setdefault(key,hashes['stream.jxs'])==hashes['stream.jxs'],f'Cross-core stream disagreement: {name}'
  budgets.setdefault(key,set()).add(c['threads'])
  for filename,digest in hashes.items():
   h=hashlib.sha256()
   with (d/filename).open('rb') as f:
    for chunk in iter(lambda:f.read(1024*1024),b''):h.update(chunk)
   assert h.hexdigest()==digest,str(d/filename)
  result=json.load((d/'result.json').open())
  verify(result,reuse)
  command=json.load((d/'command.json').open())
  if reuse:
   assert command[:3]==['taskset','-c','2' if c['threads']==1 else '2,3,4,5'],name
   command=command[3:]
  assert command[2:8]==[r['width'],r['height'],str(c['bpp']),str(c['profile']),str(c['threads']),'2' if c['threads']==1 else '2,3,4,5'],name
  log=(d/'stdout.log').read_text()
  assert 'Verified inherited C worker affinity:' in log and 'panicked' not in log,name
 assert {p.parent.name for p in files}==expected
 assert all(v=={1,4} for v in budgets.values())
 print(json.dumps(dict(verified_configurations=len(plan),verified_hashes=len(plan)*2,rounds_per_arm=30,arms_per_configuration=sum(map(len,arms(reuse).values())),cross_core_pairs=len(streams))))

if a.verify_inputs:
 root=a.input_root or pathlib.Path(json.load((a.run/'host.json').open()).get('inputs_root',a.run.parent))
 def digest(path):
  h=hashlib.sha256()
  with path.open('rb') as f:
   for chunk in iter(lambda:f.read(1024*1024),b''):h.update(chunk)
  return h.hexdigest()
 prepared=json.load((root/'input-hashes.json').open())
 for row in prepared:
  path=root/'inputs'/row['path']
  assert path.stat().st_size==int(row['width'])*int(row['height'])*3,str(path)
  assert digest(path)==row['sha256'],str(path)
 sources=list(csv.DictReader((root/'sources/selection.tsv').open(),delimiter='\t'))
 for row in sources:assert digest(root/'sources'/row['path'])==row['sha256'],row['path']
 print(json.dumps(dict(verified_prepared_inputs=len(prepared),verified_png_sources=len(sources))))
