#!/usr/bin/env python3
"""Verify a source-only reference against immutable Git blob hashes, offline by default."""
import argparse,hashlib,json,pathlib,re,subprocess
root=pathlib.Path(__file__).resolve().parents[1]


def verify(reference, expected):
 failed=[]
 for name,digest in expected.items():
  p=reference/name
  if not p.is_file():failed.append(f'missing: {name}');continue
  b=p.read_bytes();actual=hashlib.sha1(f'blob {len(b)}\0'.encode()+b).hexdigest()
  if actual!=digest:failed.append(f'mismatch: {name}')
 for p in reference.rglob('*'):
  if p.is_file() and str(p.relative_to(reference)) not in expected:
   failed.append(f'unexpected: {p.relative_to(reference)}')
 return failed


def main():
 sha=(root/'reference/upstream-revision.txt').read_text().strip()
 parser=argparse.ArgumentParser(description=__doc__)
 group=parser.add_mutually_exclusive_group()
 group.add_argument('--tree-json', type=pathlib.Path, help='Previously fetched immutable GitHub tree response')
 group.add_argument('--online',action='store_true',help='Verify against a fresh public GitHub tree response')
 parser.add_argument('--reference',type=pathlib.Path,default=root/'reference/SVT-JPEG-XS')
 parser.add_argument('--revision',help='Immutable revision for an explicitly staged candidate')
 parser.add_argument('--write-lock-candidate',type=pathlib.Path,help='Write a proposed lock after verification; never changes the active pin')
 args=parser.parse_args()
 if args.revision:
  if not re.fullmatch('[0-9a-f]{40}',args.revision):parser.error('--revision requires a full lowercase Git SHA')
  sha=args.revision
 if args.online:
  result=subprocess.run(['gh','api',f'repos/OpenVisualCloud/SVT-JPEG-XS/git/trees/{sha}?recursive=1'],check=True,capture_output=True,text=True)
  tree=json.loads(result.stdout)
 else:
  tree=json.loads((args.tree_json or root/'reference/upstream-tree.lock.json').read_text())
 if tree.get('truncated'):raise SystemExit('Git tree truncated; cannot verify')
 if 'blob_sha1' in tree:
  if tree.get('revision')!=sha:raise SystemExit('Reference lock revision differs from active pin')
  expected=tree['blob_sha1']
 else:
  expected={item['path']:item['sha'] for item in tree['tree'] if item['type']=='blob'}
 if not expected:raise SystemExit('Empty reference tree; cannot verify')
 failed=verify(args.reference,expected)
 matched=len(expected)-sum(message.startswith(('missing:','mismatch:')) for message in failed)
 print(f'{matched}/{len(expected)} reference blobs match {sha}')
 print('\n'.join(failed))
 if failed:raise SystemExit(1)
 if args.write_lock_candidate:
  with args.write_lock_candidate.open('x') as output:
   json.dump({'revision':sha,'blob_sha1':expected},output,indent=2);output.write('\n')


if __name__=='__main__':main()
