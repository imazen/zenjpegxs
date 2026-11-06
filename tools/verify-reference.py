#!/usr/bin/env python3
"""Verify a source-only reference against GitHub's immutable Git tree hashes."""
import hashlib,json,pathlib,subprocess
root=pathlib.Path(__file__).resolve().parents[1]
sha='01bc7cc7123d2e4a3e330632fabec873f3cee62b'
r=subprocess.run(['gh','api',f'repos/OpenVisualCloud/SVT-JPEG-XS/git/trees/{sha}?recursive=1'],check=True,capture_output=True,text=True)
tree=json.loads(r.stdout)
if tree.get('truncated'): raise SystemExit('Git tree truncated; cannot verify')
failed=[];count=0
for item in tree['tree']:
 if item['type']!='blob': continue
 p=root/'reference/SVT-JPEG-XS'/item['path']
 if not p.is_file(): failed.append(f'missing: {item["path"]}');continue
 b=p.read_bytes();actual=hashlib.sha1(f'blob {len(b)}\0'.encode()+b).hexdigest()
 if actual!=item['sha']:failed.append(f'mismatch: {item["path"]}')
 count+=1
print(f'{count-len(failed)}/{count} reference blobs match {sha}')
print('\n'.join(failed))
if failed:raise SystemExit(1)
