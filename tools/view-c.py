#!/usr/bin/env python3
"""Print a C source span without comments for translation review."""
import pathlib,re,sys
p=pathlib.Path(sys.argv[1]);lines=p.read_text().splitlines()
a=int(sys.argv[2]) if len(sys.argv)>2 else 1
b=int(sys.argv[3]) if len(sys.argv)>3 else len(lines)
s='\n'.join(lines[a-1:b]);s=re.sub(r'/\*.*?\*/','',s,flags=re.S);s=re.sub(r'//[^\n]*','',s)
print('\n'.join(l for l in s.splitlines() if l.strip()))
