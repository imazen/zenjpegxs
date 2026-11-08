#!/usr/bin/env python3
"""Verify a source-only reference against GitHub's immutable Git tree hashes."""
import argparse,hashlib,json,pathlib,subprocess
root=pathlib.Path(__file__).resolve().parents[1]
sha=(root/'reference/upstream-revision.txt').read_text().strip()
parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('--tree-json', type=pathlib.Path, help='Previously fetched immutable GitHub tree response, for credential-free verification')
args=parser.parse_args()
if args.tree_json:
 tree=json.loads(args.tree_json.read_text())
else:
 r=subprocess.run(['gh','api',f'repos/OpenVisualCloud/SVT-JPEG-XS/git/trees/{sha}?recursive=1'],check=True,capture_output=True,text=True)
 tree=json.loads(r.stdout)
if tree.get('truncated'): raise SystemExit('Git tree truncated; cannot verify')
failed=[]
blobs=[item for item in tree['tree'] if item['type']=='blob']
count=len(blobs)
for item in blobs:
 p=root/'reference/SVT-JPEG-XS'/item['path']
 if not p.is_file(): failed.append(f'missing: {item["path"]}');continue
 b=p.read_bytes();actual=hashlib.sha1(f'blob {len(b)}\0'.encode()+b).hexdigest()
 if actual!=item['sha']:failed.append(f'mismatch: {item["path"]}')
print(f'{count-len(failed)}/{count} reference blobs match {sha}')
print('\n'.join(failed))
if failed:raise SystemExit(1)
