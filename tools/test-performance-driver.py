#!/usr/bin/env python3
"""A rejected measurement must leave a failed progress record and its raw result."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

with tempfile.TemporaryDirectory(dir=Path.home() / 'tmp', prefix='xs-driver-control-') as name:
    root = Path(name)
    inputs = root / 'inputs'
    inputs.mkdir()
    (inputs / 'inputs.tsv').write_text('id\tlong_edge\twidth\theight\tclass\tpath\n1003\t1024\t128\t128\tcontrol\tunused.raw\n')
    binary = root / 'rejected-measurement.py'
    binary.write_text('#!/usr/bin/env python3\nimport json, pathlib, sys\npathlib.Path(sys.argv[8]).write_text(json.dumps({"comparisons": []}))\npathlib.Path(sys.argv[9]).write_bytes(b"invalid-control")\n')
    binary.chmod(0o755)
    command = [sys.executable, str(Path(__file__).with_name('run-performance.py')),
               str(binary), str(inputs), str(root / 'run'), '--pilot', '--reuse-output-only']
    result = subprocess.run(command, capture_output=True, text=True)
    assert result.returncode != 0, result.stdout
    status = json.loads((root / 'run/progress.json').read_text())
    assert status['stage'] == 'failed' and status['completed'] == 0, status
    assert 'AssertionError' in status['error'], (status, result.stderr)
    case = root / 'run' / status['cell']
    assert json.loads((case / 'result.json').read_text()) == {'comparisons': []}
    assert (case / 'stream.jxs').read_bytes() == b'invalid-control'
    assert not (case / 'sha256.json').exists()
print('Rejected-measurement control: failed progress, raw results retained, no success manifest')
