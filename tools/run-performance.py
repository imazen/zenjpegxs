#!/usr/bin/env python3
"""Sequential single-host evaluation. Run the entire driver under run-heavy."""
import argparse, csv, hashlib, itertools, json, os, pathlib, subprocess, time
p=argparse.ArgumentParser()
p.add_argument('binary',type=pathlib.Path);p.add_argument('inputs',type=pathlib.Path);p.add_argument('run',type=pathlib.Path);p.add_argument('--pilot',action='store_true');a=p.parse_args()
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
assert not (a.run/'plan.json').exists(),'Use a fresh run directory; never overwrite prior timings'
(a.run/'plan.json').write_text(json.dumps(plan,indent=2)+'\n')
metadata={'pid':os.getpid(),'binary_sha256':hashlib.sha256(a.binary.read_bytes()).hexdigest(),'cpu':subprocess.check_output(['lscpu'],text=True),'started':time.time(),'cells':len(cells)}
(a.run/'host.json').write_text(json.dumps(metadata,indent=2)+'\n')
for i,(r,bpp,profile,threads) in enumerate(cells):
 name=f"{r['id']}-{r['width']}x{r['height']}-b{bpp}-p{profile}-t{threads}"
 d=a.run/name;d.mkdir()
 command=[str(a.binary.resolve()),str((a.inputs/r['path']).resolve()),r['width'],r['height'],str(bpp),str(profile),str(threads),'2' if threads==1 else '2,3,4,5',str(d/'result.json'),str(d/'stream.jxs')]
 progress={'stage':'running','completed':i,'required':len(cells),'cell':name,'pid':os.getpid(),'updated':time.time()}
 (a.run/'progress.json').write_text(json.dumps(progress)+'\n');print(f'{i+1}/{len(cells)} {name}',flush=True)
 (d/'command.json').write_text(json.dumps(command)+'\n')
 with (d/'stdout.log').open('w') as log: result=subprocess.run(command,stdout=log,stderr=subprocess.STDOUT)
 if result.returncode:
  progress.update(stage='failed',returncode=result.returncode,updated=time.time());(a.run/'progress.json').write_text(json.dumps(progress)+'\n');raise SystemExit(f'Failed: {d}/stdout.log')
 (d/'sha256.json').write_text(json.dumps({n:hashlib.sha256((d/n).read_bytes()).hexdigest() for n in ['result.json','stream.jxs']})+'\n')
(a.run/'progress.json').write_text(json.dumps({'stage':'complete','completed':len(cells),'required':len(cells),'pid':os.getpid(),'updated':time.time()})+'\n')
