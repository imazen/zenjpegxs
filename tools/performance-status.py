#!/usr/bin/env python3
"""Read artifact progress and verify the recorded driver and current child."""
import argparse, json, pathlib
p=argparse.ArgumentParser();p.add_argument('run',type=pathlib.Path);a=p.parse_args()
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
