#!/usr/bin/env python3
"""Render the complete reusable-output comparison after its strict archive audit."""
import argparse
from datetime import datetime, timezone
import json
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument('run', type=Path)
p.add_argument('analysis', type=Path)
p.add_argument('build', type=Path)
p.add_argument('audit', type=Path)
p.add_argument('resource_log', type=Path)
p.add_argument('repeat_control', type=Path)
p.add_argument('output', type=Path)
a = p.parse_args()
x = json.loads((a.analysis / 'summary.json').read_text())
m = json.loads(a.build.read_text())
progress = json.loads((a.run / 'progress.json').read_text())
assert x['ownership_protocol'] == 'only' and x['rust_encode_arm'] == 'Rust/reuse-output'
assert x['completed'] == x['required'] == 468 and x['unreliable'] == x['incomplete'] == 0
assert progress['stage'] == 'complete' and progress['completed'] == progress['required'] == 468
host = json.loads((a.run / 'host.json').read_text())
assert host['binary_sha256'] == m['binary_sha256']
assert m['ownership_protocol'] == 7 and m['profiling_coz'] is False
assert m['flags'] == dict(target_cpu_native=False, rust_lto='thin', codegen_units=1,
    debug='line-tables-only', c_native=False, c_lto=False)
for resume in a.run.glob('resume-*.json'):
    assert json.loads(resume.read_text())['binary_sha256'] == m['binary_sha256']
audits = [json.loads(line) for line in a.audit.read_text().splitlines() if line.startswith('{')]
artifacts = next(v for v in audits if 'verified_configurations' in v)
inputs = next(v for v in audits if 'verified_prepared_inputs' in v)
assert artifacts == dict(verified_configurations=468, verified_hashes=936,
    rounds_per_arm=30, arms_per_configuration=5, cross_core_pairs=234)
assert inputs == dict(verified_prepared_inputs=47, verified_png_sources=12)
trailers = [line for line in a.resource_log.read_text().splitlines() if line.startswith('run-heavy: done')]
assert trailers and 'rc=0 ' in trailers[-1]
repeat = json.loads(a.repeat_control.read_text())
assert len(repeat['cells']) == 4 and all(c['unreliable_flags'] == 0 for c in repeat['cells'])
for directory in repeat['before'] + repeat['after']:
    assert json.loads((Path(directory) / 'host.json').read_text())['binary_sha256'] == m['binary_sha256']
assert not a.output.exists(), 'Preserve earlier reports'
ratio = lambda group, key: f"{1/group[key]:.3f}×"
lines = [f'# Optimized real-image C / Rust comparison — {datetime.now(timezone.utc):%Y-%m-%d}', '',
    'Complete: 468/468 configurations; every arm has 30 rounds. All C encoder bytes and decoder pixels agree.', '',
    '**Times below are Rust / C. Below 1 means Rust is faster.** Ratios are geometric means of matched cell ratios, with equal weight per configuration. They describe this fixed subset, without population confidence intervals.', '',
    '| Physical cores | Cases | Encode, mean | Decode, mean | Encode, median | Decode, median |',
    '|---|---:|---:|---:|---:|---:|']
for threads in [1, 4]:
    g = x['groups'][f'threads={threads}']
    lines.append(f"| {threads} | {g['cells']} | {ratio(g,'encode')} | {ratio(g,'decode')} | {ratio(g,'encode_median')} | {ratio(g,'decode_median')} |")
g = x['all']
lines += ['', f"Whole-set mean-based times: encode {ratio(g,'encode')}, decode {ratio(g,'decode')}. Raw Rust wins: encode {g['encode_wins']}/468 and decode {g['decode_wins']}/468; these counts are descriptive, not significance tests.", '',
    '| Long-edge bucket | Cores | Cases | Encode | Decode |', '|---|---:|---:|---:|---:|']
for edge in [64, 256, 1024, 4096]:
    for threads in [1, 4]:
        g = x['groups'][f'edge={edge},threads={threads}']
        label = 'Native, capped at 4096' if edge == 4096 else str(edge)
        lines.append(f"| {label} | {threads} | {g['cells']} | {ratio(g,'encode')} | {ratio(g,'decode')} |")
lines += ['', '| Preset | Cores | Cases | Encode | Decode |', '|---|---:|---:|---:|---:|']
for profile, label in [(0,'LowLatency + RCT'), (1,'LowCpu, independent RGB')]:
    for threads in [1,4]:
        g = x['groups'][f'profile={profile},threads={threads}']
        lines.append(f"| {label} | {threads} | {g['cells']} | {ratio(g,'encode')} | {ratio(g,'decode')} |")
lines += ['',
    'The fixed selection contains 12 imazen-26 PNG-v3 sources, three each from photos, screens, line/document and mixed content, producing 47 opaque RGB8 sizes without upscaling. Rates are 2/4/8 bpp; the tiny bucket uses 8 only. The [selection](representative-selection.tsv) and [protocol](README.md) preserve inputs and settings. The presets also differ in colour transform: C rejects LowCpu + RCT, so this does not isolate CPU-profile cost.', '',
    'Both encoders reuse caller-owned output buffers; Rust uses `Encoder::encode_into`. Both decoders reuse output planes. The original owned Rust API remains available but is outside this protocol. C also has an owned-output control retained in the raw data. File I/O, layout conversion, construction, warmup and parity verification are outside timed calls. This measures synchronous frame-call latency, not multiple in-flight frame throughput.', '',
    'The separate [allocation sweep](optimization_2026-11-06.md#full-reusable-allocation-grid) passes all 468 configurations: 1,872 C/Rust one-versus-ten-frame pairs add zero calls for nine additional frames. This is steady-state reusable-output parity; it does not isolate constructor allocation or claim the owned API allocates nothing.', '',
    'Measurements use Ryzen 9 5900XT, CPU 2 or distinct physical CPUs 2–5, with runtime dispatch. Neither build uses target-cpu=native. Rust uses release thin LTO; C uses CMake Release, NATIVE=OFF and LTO=OFF. CPU frequency was not controlled. Clear global reliability flags do not rule out individual-arm variance; median sensitivity and repeated controls must be read alongside mean ratios. Coverage here is RGB8 on this host; other formats, depths, modes and CPUs are outside the timing grid.', '',
    f"Codec commit `{m['codec_commit']}`; build snapshot `{m['source_commit']}`; executable SHA-256 `{m['binary_sha256']}`. C is pinned to `01bc7cc7123d2e4a3e330632fabec873f3cee62b` with the two explicit [Sd-row corrections](../reference/patches/README.md).", '',
    f"Rust: `{m['rustc'].splitlines()[0]}`. C: `{m['cc'].splitlines()[0]}`.", '',
    'Audit passed 936 result/stream checksums, 234 cross-core byte-identity pairs, 47 prepared inputs and 12 source PNGs. Whole-run memory below includes both implementations and harness setup; it is not per-codec memory.', '',
    '```text', trailers[-1], '```', '',
    f"Raw run: `{a.run}`. Derived cell table: `{a.analysis / 'cells.tsv'}`. Build record: `{a.build}`. No parameter or product default is fitted from these measurements.", '',
    'A four-cell photo control repeats this same executable, settings and bytes before and after the full run. The table reports the range of after/before median times, without attributing movement to code changes. In particular, the decoder repeat shows appreciable timing variation despite clear global reliability flags.', '',
    '| Same-binary arm | Minimum time ratio | Maximum time ratio |', '|---|---:|---:|']
for arm in ['encode/Rust/reuse-output', 'encode/C/reuse-output', 'decode/Rust/reuse-output', 'decode/C/reuse-output']:
    ratios = [1/c['arms'][arm]['before_over_after'] for c in repeat['cells']]
    lines.append(f'| {arm} | {min(ratios):.3f}× | {max(ratios):.3f}× |')
lines += ['', f'Repeat-control details: `{a.repeat_control}`.', '']
a.output.write_text('\n'.join(lines))
