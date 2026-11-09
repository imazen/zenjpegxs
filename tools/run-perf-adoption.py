#!/usr/bin/env python3
"""Paired frame-level zenbench runs with explicit quantizer and pinned C controls."""
import argparse
from datetime import datetime, timezone
import hashlib
import getpass
import json
import os
from pathlib import Path
import subprocess


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    p = argparse.ArgumentParser(__doc__)
    for name in ['before', 'after', 'inputs', 'output']:
        p.add_argument(name, type=Path)
    p.add_argument("--cpuset", action="store_true", help="Enforce a per-cell systemd CPU scope on hybrid CPUs")
    p.add_argument("--quantizer", choices=["uniform", "deadzone", "lossless"], default="uniform")
    p.add_argument("--baseline-commit", default="66127e152257")
    p.add_argument("--one-cpu", default="2")
    p.add_argument("--four-cpus", default="2,3,4,5")
    p.add_argument("--memory", default="12G")
    a = p.parse_args()
    a.output.mkdir(parents=True, exist_ok=False)
    meta = dict(stage='prepare', pid=os.getpid(), baseline_product_commit=a.baseline_commit, quantizer=a.quantizer,
                binary_sha256={arm: sha(getattr(a, arm)) for arm in ['before', 'after']},
                completed=[], required=16, started_utc=datetime.now(timezone.utc).isoformat())
    def save():
        meta['last_check_utc'] = datetime.now(timezone.utc).isoformat()
        (a.output / 'progress.json').write_text(json.dumps(meta, indent=2) + '\n')
    source_root = Path(__file__).resolve().parents[1]
    meta['candidate_source_sha256'] = {str(p.relative_to(source_root)): sha(p) for p in
        [*sorted((source_root/'rust/crates/zenjpegxs/src').rglob('*.rs')), source_root/'rust/crates/zenjpegxs-cref/examples/performance.rs']}
    save()
    try:
        for pair in range(2):
            for input_id, w, h in [('1003', 1024, 768), ('8201', 1920, 1080)]:
                source = a.inputs / f'{input_id}-{w}x{h}.rgb'
                assert source.stat().st_size == w * h * 3
                for threads in [1, 4]:
                    cpus = a.one_cpu if threads == 1 else a.four_cpus
                    order = ['before', 'after'] if pair == 0 else ['after', 'before']
                    for arm in order:
                        name = f'p{pair}-{input_id}-t{threads}-{arm}'
                        cell = a.output / name
                        cell.mkdir()
                        command = ['taskset', '-c', cpus, str(getattr(a, arm).resolve()),
                                   str(source.resolve()), str(w), str(h), '4', '0', str(threads), cpus,
                                   str(cell / 'result.json'), str(cell / 'stream.jxs')]
                        env = dict(os.environ, XS_BENCH_REUSE_OUTPUT='only')
                        env.pop('XS_BENCH_UNIFORM', None)
                        env.pop('XS_BENCH_LOSSLESS', None)
                        if a.quantizer == 'uniform':
                            env['XS_BENCH_UNIFORM'] = '1'
                        elif a.quantizer == 'lossless':
                            env['XS_BENCH_LOSSLESS'] = '1'
                        if a.cpuset:
                            env.update(ZENBENCH_CPU_POLICY='performance', ZENBENCH_CPU_SET=cpus)
                            preserve = '--preserve-env=TMPDIR,XS_BENCH_UNIFORM,XS_BENCH_LOSSLESS,XS_BENCH_REUSE_OUTPUT,ZENBENCH_CPU_POLICY,ZENBENCH_CPU_SET,ZENBENCH_GATE_TRACE'
                            # A system scope enables cpuset even when the user
                            # manager has no delegated cpuset controller. Keep a
                            # hard memory cap here and run the workload as caller.
                            command = ['sudo', '-n', preserve, 'systemd-run', '--scope', '--quiet',
                                       '-p', 'AllowedCPUs='+cpus, '-p', 'MemoryMax='+a.memory,
                                       '-p', 'MemorySwapMax=0', '--', 'sudo', '-n',
                                       '-u', getpass.getuser(), preserve, '--', *command]
                        meta.update(stage=name, command=command)
                        save()
                        (cell / 'command.json').write_text(json.dumps(dict(argv=command,
                            env={k:v for k,v in env.items() if k.startswith(('XS_BENCH_', 'ZENBENCH_'))},
                            input_sha256=sha(source)), indent=2)+'\n')
                        with (cell / 'run.log').open('xb') as log:
                            child = subprocess.Popen(command, env=env, stdout=log, stderr=subprocess.STDOUT)
                            meta['child_pid'] = child.pid
                            save()
                            rc = child.wait()
                        assert rc == 0, (name, rc)
                        result = json.loads((cell / 'result.json').read_text())
                        assert result, name
                        meta['completed'].append(dict(name=name, input_sha256=sha(source),
                            stream_sha256=sha(cell/'stream.jxs'), result_sha256=sha(cell/'result.json'),
                            log_sha256=sha(cell/'run.log')))
                        save()
                        print(name, 'passed', flush=True)
                    left = a.output / f'p{pair}-{input_id}-t{threads}-before/stream.jxs'
                    right = a.output / f'p{pair}-{input_id}-t{threads}-after/stream.jxs'
                    assert left.read_bytes() == right.read_bytes()
        meta['stage'] = 'complete'
    except BaseException as error:
        meta.update(stage='failed', failure=repr(error))
        raise
    finally:
        save()


if __name__ == '__main__':
    main()
