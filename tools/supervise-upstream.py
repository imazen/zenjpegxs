#!/usr/bin/env python3
"""Record live upstream-suite progress from its artifact log and verified processes."""
import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import re
import subprocess


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('run', type=Path)
    args = parser.parse_args()
    root = args.run.resolve(strict=True)
    meta = json.loads((root/'progress.json').read_text())
    log = root/'tests.log'
    lines = log.read_text().splitlines() if log.exists() else []
    required = [int(m.group(1)) for line in lines
                if (m := re.search(r'\[==========\] Running (\d+) tests?', line))]
    children = []
    for line in subprocess.check_output(['ps','-eo','pid,ppid,comm'], text=True).splitlines()[1:]:
        pid, parent, command = line.split(maxsplit=2)
        if int(parent) == meta['pid']:
            try:
                argv = (Path('/proc')/pid/'cmdline').read_bytes().split(b'\0')
                binary_matches = bool(argv and argv[0].decode() == meta.get('binary'))
            except (FileNotFoundError, ProcessLookupError):
                binary_matches = False
            children.append(dict(pid=int(pid), command=command, binary_matches=binary_matches))
    state = dict(checked_utc=datetime.now(timezone.utc).isoformat(), run_directory=str(root),
                 stage=meta['stage'], runner_pid=meta['pid'],
                 runner_alive=(Path('/proc')/str(meta['pid'])).exists(), children=children,
                 completed_tests=sum(line.startswith('[       OK ]') for line in lines),
                 required_tests=required[-1] if required else None,
                 failed_tests=[line for line in lines if line.startswith('[  FAILED  ]')],
                 binary_sha256=meta.get('binary_sha256'), library_sha256=meta.get('library_sha256'),
                 last_output=lines[-4:], failure=meta.get('failure'))
    (root/'supervision.json').write_text(json.dumps(state,indent=2)+'\n')
    print(json.dumps(state,indent=2))


if __name__ == '__main__':
    main()
