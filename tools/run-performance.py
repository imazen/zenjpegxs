#!/usr/bin/env python3
"""Sequential single-host evaluation. Run the entire driver under run-heavy."""
import argparse, csv, hashlib, itertools, json, os, pathlib, shutil, subprocess, time
from performance_protocol import read_protocol, verify
p=argparse.ArgumentParser()
p.add_argument('binary',type=pathlib.Path);p.add_argument('inputs',type=pathlib.Path);p.add_argument('run',type=pathlib.Path);p.add_argument('--pilot',action='store_true');p.add_argument('--resume',action='store_true')
ownership=p.add_mutually_exclusive_group();ownership.add_argument('--reuse-output',action='store_true');ownership.add_argument('--reuse-output-only',action='store_true');a=p.parse_args()
reuse='only' if a.reuse_output_only else a.reuse_output
a.run.mkdir(parents=True,exist_ok=True)
rows=list(csv.DictReader((a.inputs/'inputs.tsv').open(),delimiter='\t'))
cells=[]
for r in rows:
 for bpp,profile,threads in itertools.product([2,4,8],[0,1],[1,4]):
  # Tiny frames have a large header floor: evaluate 8 bpp only, fixed before timings.
  if int(r['long_edge'])==64 and bpp!=8:continue
  cells.append((r,bpp,profile,threads))
# Visit all content classes at each size before the next size; no input or setting changes.
cells.sort(key=lambda c:(int(c[0]['long_edge']),c[0]['class'],c[0]['id'],*c[1:]))
if a.pilot: cells=[c for c in cells if c[0]['id']=='1003' and c[0]['long_edge']=='1024' and c[1]==4]
plan=[dict(input=r,bpp=b,profile=p,threads=t) for r,b,p,t in cells]
assert cells,'No configurations selected'
stamp=str(time.time_ns());verified=set()
if a.resume:
 assert read_protocol(a.run)==reuse,'Frozen output ownership protocol changed'
 assert json.load((a.run/'plan.json').open())==plan,'Frozen plan changed'
 shutil.copy2(a.run/'progress.json',a.run/f'progress-before-resume-{stamp}.json')
 for r,bpp,profile,threads in cells:
  name=f"{r['id']}-{r['width']}x{r['height']}-b{bpp}-p{profile}-t{threads}"
  d=a.run/name
  if not (d/'sha256.json').exists():continue  # This case will be measured below.
  hashes=json.load((d/'sha256.json').open())
  assert set(hashes)=={'result.json','stream.jxs'}
  for n,digest in hashes.items():assert hashlib.sha256((d/n).read_bytes()).hexdigest()==digest,str(d/n)
  result=json.load((d/'result.json').open());verify(result,reuse)
  verified.add(name)
 print(f'Resume verified {len(verified)}/{len(cells)} completed configurations; all remaining configurations will run',flush=True)
else:
 assert not (a.run/'plan.json').exists(),'Use a fresh run directory or explicit --resume'
 (a.run/'plan.json').write_text(json.dumps(plan,indent=2)+'\n')
 if reuse:(a.run/'protocol.json').write_text(json.dumps({'version':7,'reusable_rust_encode_only':True} if reuse=='only' else {'version':6,'reusable_rust_encode':True})+'\n')
env=os.environ.copy()
env.pop('XS_BENCH_REUSE_OUTPUT',None)
if reuse:env['XS_BENCH_REUSE_OUTPUT']='only' if reuse=='only' else '1'
metadata={'pid':os.getpid(),'binary_sha256':hashlib.sha256(a.binary.read_bytes()).hexdigest(),'inputs_root':str(a.inputs.resolve().parent),'cpu':subprocess.check_output(['lscpu'],text=True),'started':time.time(),'cells':len(cells),'verified_existing':len(verified)}
(a.run/(f'resume-{stamp}.json' if a.resume else 'host.json')).write_text(json.dumps(metadata,indent=2)+'\n')
for i,(r,bpp,profile,threads) in enumerate(cells):
 name=f"{r['id']}-{r['width']}x{r['height']}-b{bpp}-p{profile}-t{threads}"
 if name in verified:continue
 d=a.run/name
 if d.exists():
  assert a.resume,'Preserve earlier case output'
  backup=a.run/'failed-attempts';backup.mkdir(exist_ok=True);d.rename(backup/f'{name}-{stamp}')
 d.mkdir()
 command=[str(a.binary.resolve()),str((a.inputs/r['path']).resolve()),r['width'],r['height'],str(bpp),str(profile),str(threads),'2' if threads==1 else '2,3,4,5',str(d/'result.json'),str(d/'stream.jxs')]
 # Establish inherited affinity before any harness or native worker starts.
 if reuse:command=['taskset','-c',command[7],*command]
 progress={'stage':'running','completed':i,'required':len(cells),'cell':name,'pid':os.getpid(),'updated':time.time()}
 (a.run/'progress.json').write_text(json.dumps(progress)+'\n');print(f'{i+1}/{len(cells)} {name}',flush=True)
 (d/'command.json').write_text(json.dumps(command)+'\n')
 with (d/'stdout.log').open('w') as log: result=subprocess.run(command,env=env,stdout=log,stderr=subprocess.STDOUT)
 if result.returncode:
  progress.update(stage='failed',returncode=result.returncode,updated=time.time());(a.run/'progress.json').write_text(json.dumps(progress)+'\n');raise SystemExit(f'Failed: {d}/stdout.log')
 try:
  verify(json.load((d/'result.json').open()),reuse)
  (d/'sha256.json').write_text(json.dumps({n:hashlib.sha256((d/n).read_bytes()).hexdigest() for n in ['result.json','stream.jxs']})+'\n')
 except BaseException as error:
  progress.update(stage='failed',error=repr(error),updated=time.time())
  (a.run/'progress.json').write_text(json.dumps(progress)+'\n')
  raise
(a.run/'progress.json').write_text(json.dumps({'stage':'complete','completed':len(cells),'required':len(cells),'pid':os.getpid(),'updated':time.time()})+'\n')
