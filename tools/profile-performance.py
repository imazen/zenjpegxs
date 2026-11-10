#!/usr/bin/env python3
"""Single-host isolated profiler runs. Invoke under run-heavy; never concurrently."""
import argparse, csv, hashlib, json, os, pathlib, subprocess
p = argparse.ArgumentParser()
p.add_argument('binary', type=pathlib.Path)
p.add_argument('baseline', type=pathlib.Path)
p.add_argument('output', type=pathlib.Path)
p.add_argument('--tool', choices=['prepare', 'check', 'stat', 'cpu', 'memory', 'heap', 'coz'], required=True)
p.add_argument('--arm', choices=['rust-encode', 'rust-encode-reused', 'c-encode', 'c-encode-owned', 'rust-decode', 'c-decode'], default='rust-encode')
p.add_argument('--id', default='1003')
p.add_argument('--edge', default='1024')
p.add_argument('--bpp', type=int, default=4)
p.add_argument('--profile', type=int, choices=[0, 1], default=0)
p.add_argument('--threads', type=int, choices=[1, 4], default=1)
p.add_argument('--frames', type=int, default=300)
p.add_argument('--cpus', help='Explicit CPU affinity for the workload')
p.add_argument('--tag', required=True)
p.add_argument('--coz')
p.add_argument('--stream', type=pathlib.Path, help='Explicit previously parity-gated stream')
mode = p.add_mutually_exclusive_group()
mode.add_argument('--uniform', action='store_true', help='Use uniform quantization for encoder controls')
mode.add_argument('--lossless', action='store_true', help='Use lossless coding for encoder controls')
p.add_argument('--events', default='{cycles:u,instructions:u,branches:u,branch-misses:u},task-clock,context-switches,page-faults')
a = p.parse_args()
rows = list(csv.DictReader((a.baseline / 'inputs/inputs.tsv').open(), delimiter='\t'))
selected = [r for r in rows if r['id'] == a.id and r['long_edge'] == a.edge]
assert len(selected) == 1
row = selected[0]
case = f"{row['id']}-{row['width']}x{row['height']}-b{a.bpp}-p{a.profile}-t{a.threads}"
fixture = a.output / 'fixtures' / f"{row['id']}-{row['width']}x{row['height']}-b{a.bpp}-p{a.profile}.pixels"
fixture.parent.mkdir(parents=True, exist_ok=True)
d = a.output / f'{case}-{a.arm}-{a.tool}-{a.tag}'
d.mkdir()
args = [str(a.binary.resolve()), str(a.baseline / 'inputs' / row['path']), row['width'], row['height'], str(a.bpp), str(a.profile), str(a.threads), a.cpus or ('2' if a.threads == 1 else '2,3,4,5'), str(d / 'result.json'), str(a.stream.resolve() if a.stream else a.baseline / 'full-v5' / case / 'stream.jxs')]
env = os.environ.copy()
if a.uniform:
    env['XS_BENCH_UNIFORM'] = '1'
    env.pop('XS_BENCH_LOSSLESS', None)
elif a.lossless:
    env['XS_BENCH_LOSSLESS'] = '1'
    env.pop('XS_BENCH_UNIFORM', None)
env.update(XS_PROFILE_ARM='prepare' if a.tool == 'prepare' else a.arm, XS_PROFILE_FRAMES=str(a.frames), XS_PROFILE_PIXELS=str(fixture), DEBUGINFOD_URLS='', XS_PROFILE_PID_FILE=str(d / 'workload.pid'))
if a.tool == 'prepare':
    assert not fixture.exists()
elif a.arm.endswith('decode'):
    if not fixture.is_file():
        # The independent C fixture is prepared in a separate, unprofiled
        # process before constructing any profiler command or control FIFO.
        # This also supports explicit non-default preset/geometry selections.
        prepare_env = dict(env, XS_PROFILE_ARM='prepare')
        (d / 'prepare-command.json').write_text(json.dumps(args, indent=2) + '\n')
        with (d / 'prepare.log').open('x') as prepare_log:
            subprocess.run(args, env=prepare_env, stdout=prepare_log, stderr=subprocess.STDOUT, check=True)
    assert fixture.stat().st_size == 3 * int(row['width']) * int(row['height'])
command = args
if a.tool in ['stat', 'cpu', 'memory']:
    scratch = pathlib.Path(os.environ['TMPDIR']) / 'zenjpegxs-profiler-control' / hashlib.sha256(str(d.resolve()).encode()).hexdigest() / d.name
    scratch.mkdir(parents=True)
    control = scratch / 'control'
    ack = scratch / 'ack'
    os.mkfifo(control)
    os.mkfifo(ack)
    env.update(XS_PERF_CONTROL=str(control), XS_PERF_ACK=str(ack))
    options = ['--delay=-1', '--control=fifo:' + str(control) + ',' + str(ack)]
    sudo = ['sudo', '-n', '--preserve-env=XS_PROFILE_ARM,XS_PROFILE_FRAMES,XS_PROFILE_PIXELS,XS_PERF_CONTROL,XS_PERF_ACK,XS_PROFILE_PID_FILE,XS_BENCH_UNIFORM,XS_BENCH_LOSSLESS,TMPDIR,DEBUGINFOD_URLS']
    if a.tool == 'stat':
        command = sudo + ['perf', 'stat', *options, '-x', '\t', '-e', a.events, '-o', str(d / 'counters.tsv'), '--', *args]
    elif a.tool == 'cpu':
        command = sudo + ['perf', 'record', *options, '-F', '997', '-e', 'cycles:u', '--call-graph', 'dwarf,16384', '-o', str(d / 'perf.data'), '--', *args]
    else:
        command = sudo + ['perf', 'mem', 'record', '-a', '-C', a.cpus or ('2' if a.threads == 1 else '2-5'), '-c', '100000', *options, '-o', str(d / 'perf.data'), '--', *args]
elif a.tool == 'heap':
    command = ['heaptrack', '-o', str(d / 'heaptrack.zst'), *args]
elif a.tool == 'coz':
    assert a.coz
    command = [a.coz, 'run', '-o', str(d / 'profile.coz'), '--source-scope', '%zenjpegxs/src/%', '---', *args]
meta = dict(command=command, arm=a.arm, frames=a.frames, tool=a.tool, input=row, binary_sha256=hashlib.sha256(a.binary.read_bytes()).hexdigest(), stream_sha256=hashlib.sha256(pathlib.Path(args[9]).read_bytes()).hexdigest(), environment={k: env[k] for k in env if k.startswith('XS_')})
if fixture.is_file():
    meta['pixel_fixture_sha256'] = hashlib.sha256(fixture.read_bytes()).hexdigest()
(d / 'command.json').write_text(json.dumps(meta, indent=2) + '\n')
print('RUN', d, flush=True)
with (d / 'stdout.log').open('w') as log:
    child = subprocess.Popen(command, env=env, stdout=log, stderr=subprocess.STDOUT)
    (d / 'progress.json').write_text(json.dumps(dict(stage='running', parent=os.getpid(), pid=child.pid, command=command)) + '\n')
    returncode = child.wait()
(d / 'progress.json').write_text(json.dumps(dict(stage='recorded' if returncode == 0 else 'failed', pid=child.pid, returncode=returncode)) + '\n')
assert returncode == 0, f'{d}/stdout.log: exit {returncode}'
if a.tool in ['cpu', 'memory']:
    # perf records under sudo; subsequent analysis and artifact backup run as
    # the caller. Change ownership without changing the recording's contents.
    # Mapped network storage can make readable recordings appear owned by an
    # anonymous UID and reject chown. Preserve that file; analysis uses perf -f.
    if not os.access(d / 'perf.data', os.R_OK):
        subprocess.run(['sudo', '-n', 'chown', f'{os.getuid()}:{os.getgid()}',
                        str(d / 'perf.data')], check=True)
if a.tool == 'stat':
    counters = (d / 'counters.tsv').read_text()
    assert '<not counted>' not in counters and '<not supported>' not in counters, counters
if a.tool != 'prepare':
    result = json.load((d / 'result.json').open())
    assert result['arm'] == a.arm and result['profiled_frames'] == a.frames and result['parity_verified']
    if a.tool == 'coz':
        records = [json.loads(line) for line in (d / 'profile.coz').read_text().splitlines() if line.strip()]
        assert any(r['type'] == 'experiment' for r in records), 'No causal experiments recorded'
        assert any(r['type'] == 'throughput-point' and r['name'] == 'jpegxs-frame' and r['delta'] > 0 for r in records), 'No frame progress recorded'
else:
    assert fixture.stat().st_size == 3 * int(row['width']) * int(row['height'])
(d / 'progress.json').write_text(json.dumps(dict(stage='complete', pid=child.pid, returncode=0, parity_verified=True)) + '\n')
print('VERIFIED', d, flush=True)
