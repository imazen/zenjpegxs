#!/usr/bin/env python3
"""Independent replay from frozen fork archives and a freshly fetched ISO archive.

Caller serializes work and applies run-heavy. Every output is new and retained.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import urllib.request
import xml.etree.ElementTree as ET
import zipfile

HERE = Path(__file__).resolve().parent
ISO_URL = 'https://standards.iso.org/iso-iec/21122/-5/ed-3/en/ISO_IEC_21122-5_ED-3.zip'
ISO_SHA = '36efc26b92a09b7447bc6e580c902d5c19ee9e919b324609768e390d38621835'
SOURCES = {'oxide': 'ce730b749eed0dd41cb78b39cd44b25e520f48d8733d9e7665a698d78833e5a1',
           'svt': 'c5bca9dabfafce974e730f15090282c3645ccc2229422d72bf51b6610a21ed13'}
FILTER = 'AutomaticProfileConstraints.*:StreamProfile*:StreamLevel*:ProfileLevel*'


def sha(path):
    h = hashlib.sha256()
    with path.open('rb') as source:
        while block := source.read(1024 * 1024):
            h.update(block)
    return h.hexdigest()


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('artifacts', type=Path)
    parser.add_argument('archives', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    base, archives, out = [p.resolve() for p in [args.artifacts, args.archives, args.output]]
    out.mkdir(parents=True, exist_ok=False)
    meta = dict(stage='prepare', pid=os.getpid(), started_utc=datetime.now(timezone.utc).isoformat(),
                sources=SOURCES, iso_url=ISO_URL, iso_sha256=ISO_SHA, commands=[], completed=[])

    def save():
        meta['last_check_utc'] = datetime.now(timezone.utc).isoformat()
        (out / 'progress.json').write_text(json.dumps(meta, indent=2) + '\n')

    def run(name, command, expected=0, env=None):
        command = list(map(str, command))
        meta.update(stage=name, command=command)
        meta['commands'].append(dict(name=name, argv=command, expected_rc=expected))
        save()
        with (out / (name + '.log')).open('xb') as log:
            child = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT, env=env)
            meta['child_pid'] = child.pid
            save()
            code = child.wait()
        assert code == expected, (name, code, expected)
        meta['completed'].append(dict(name=name, rc=code, log_sha256=sha(out / (name + '.log'))))
        save()

    try:
        for name, expected in SOURCES.items():
            archive = archives / (name + '-final.tar')
            assert sha(archive) == expected
            destination = out / name
            destination.mkdir()
            with tarfile.open(archive) as source:
                source.extractall(destination, filter='data')
        shutil.copy2(base / 'oxide-after/Cargo.lock', out / 'oxide/Cargo.lock')
        meta['oxide_lock_sha256'] = sha(out / 'oxide/Cargo.lock')
        iso_zip = out / 'iso-ed3.zip'
        with urllib.request.urlopen(ISO_URL, timeout=120) as source, iso_zip.open('xb') as target:
            while block := source.read(1024 * 1024):
                target.write(block)
        assert sha(iso_zip) == ISO_SHA
        with zipfile.ZipFile(iso_zip) as source:
            source.extractall(out / 'iso')
        candidates = list((out / 'iso').rglob('libjxs/src/dwt.c'))
        assert len(candidates) == 1
        iso = candidates[0].parents[2]
        meta['iso_dwt_sha256'] = sha(candidates[0])
        assert meta['iso_dwt_sha256'] == '8054b61afb139a4a889aed8b6830bcaf03e81e4115c0bfa00ae34bc636f7ccaf'
        run('reference-dwt-build', ['cc', '-O2', '-fsanitize=undefined', '-fno-sanitize-recover=all',
            '-I', iso / 'libjxs/src', '-I', iso / 'libjxs/public', HERE / 'reference-dwt.c',
            iso / 'libjxs/src/dwt.c', '-o', out / 'reference-dwt'])
        run('reference-dwt', [out / 'reference-dwt'])
        expected = [s for s in (out / 'oxide/tests/data/dwt-ed3.txt').read_text().splitlines() if s and not s.startswith('#')]
        actual = (out / 'reference-dwt.log').read_text().splitlines()
        assert actual == expected and len(actual) == 798
        meta['regenerated_coefficient_cases'] = len(actual)

        run('oxide-before', [base / 'binaries/oxide-before-final-regressions', 'reference_order_tests', '--nocapture'], 101)
        assert re.search(r'test result: FAILED\. 0 passed; 4 failed;', (out / 'oxide-before.log').read_text())
        rust_env = dict(os.environ, RUST_TEST_THREADS='4')
        run('oxide-after', ['cargo', 'test', '--locked', '--manifest-path', out / 'oxide/Cargo.toml',
            '--target-dir', base / 'oxide-after/target', '--lib'], env=rust_env)
        assert re.search(r'test result: ok\. 696 passed; 0 failed;', (out / 'oxide-after.log').read_text())
        run('oxide-encoder-pins', ['cargo', 'test', '--locked', '--manifest-path', out / 'oxide/Cargo.toml',
            '--target-dir', base / 'oxide-after/target', '--test', 'encoder_conformance'], env=rust_env)

        run('svt-before', [base / 'binaries/svt-before-final-regressions', '--gtest_filter=' + FILTER,
            '--gtest_output=xml:' + str(out / 'svt-before.xml')], 1)
        before = ET.parse(out / 'svt-before.xml').getroot()
        assert int(before.get('tests')) == 42 and int(before.get('failures')) == 7
        run('svt-configure', ['cmake', '-S', out / 'svt', '-B', out / 'svt-build', '-G', 'Ninja',
            '-DCMAKE_BUILD_TYPE=Release', '-DBUILD_TESTING=ON', '-DBUILD_APPS=OFF'])
        run('svt-build', ['cmake', '--build', out / 'svt-build', '-j4'])
        streams = out / 'svt-streams'
        streams.mkdir()
        svt_env = dict(os.environ, JPEGXS_PROFILE_ARTIFACT_DIR=str(streams))
        run('svt-after', [out / 'svt/Bin/Release/SvtJpegxsUnitTests', '--gtest_filter=' + FILTER,
            '--gtest_output=xml:' + str(out / 'svt-after.xml')], env=svt_env)
        after = ET.parse(out / 'svt-after.xml').getroot()
        assert int(after.get('tests')) == 42 and int(after.get('failures')) == 0
        run('iso-configure', ['cmake', '-S', iso, '-B', out / 'iso-build', '-G', 'Ninja', '-DCMAKE_BUILD_TYPE=Release'])
        run('iso-build', ['cmake', '--build', out / 'iso-build', '--target', 'jxs', '-j4'])
        run('iso-driver-build', ['cc', '-O2', '-I', iso / 'libjxs/public', HERE / 'reference-decode.c',
            out / 'iso-build/bin/libjxs.a', '-lm', '-o', out / 'reference-decode'])
        run('iso-samples', ['python3', HERE / 'check-reference-decode.py', out / 'reference-decode', streams,
            out / 'iso-samples', '--expected', '476'])
        samples = json.loads((out / 'iso-samples/receipt.json').read_text())
        assert samples['passed'] == 476 and not samples['failures']
        meta.update(stage='complete', observed=dict(oxide_before_failed=4, oxide_after_units_passed=696,
            svt_before_failed=7, svt_after_passed=42, independent_iso_sample_matches=476),
            reference_decode_sha256=sha(out / 'reference-decode'))
    except BaseException as error:
        meta.update(stage='failed', failure=repr(error))
        raise
    finally:
        save()
    print(json.dumps({k: v for k, v in meta.items() if k not in ['commands']}, indent=2))


if __name__ == '__main__':
    main()
