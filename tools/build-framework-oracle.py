#!/usr/bin/env python3
"""Build pinned C/FFmpeg and a test-only Rust frame ABI interposer.

Run through run-heavy on an eligible host. Never alters the pristine SDK,
installed FFmpeg, or an existing output directory. Preserves every command/log.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

FFMPEG_REVISION = 'a35157abb96167fd7308edc92b55408d5bb084b0'
ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--rust-library', required=True, type=Path)
    parser.add_argument('--jobs', default=4, type=int)
    parser.add_argument('--resume-frontends', action='store_true', help='Preserve the prior attempt, then rebuild existing frontends')
    parser.add_argument('--frontend-oracle',type=Path,help='Reuse verified immutable frontend/SDK artifacts in a fresh bridge build')
    parser.add_argument('--parser-payload-skip', action='store_true', help='Apply the explicit upstream Lcod payload-skip update after the pinned integration chain')
    args = parser.parse_args()
    if args.frontend_oracle and args.resume_frontends:
        parser.error('frontend reuse requires a fresh output directory')
    output = args.output.resolve()
    if not args.resume_frontends:
        output.mkdir(parents=True, exist_ok=False)
    library = args.rust_library.resolve(strict=True)
    meta = dict(stage='prepare', pid=os.getpid(), commands=[],
                started_utc=datetime.now(timezone.utc).isoformat(),
                ffmpeg_revision=FFMPEG_REVISION, parser_payload_skip=args.parser_payload_skip,
                rust_library_sha256=hashlib.sha256(library.read_bytes()).hexdigest())
    attempt = 1
    if args.resume_frontends:
        previous = json.loads((output/'progress.json').read_text())
        assert previous.get('parser_payload_skip', False) == args.parser_payload_skip
        assert previous['ffmpeg_revision'] == FFMPEG_REVISION
        assert previous['rust_library_sha256'] == meta['rust_library_sha256']
        attempt = previous.get('attempt', 1)+1
        shutil.copy2(output/'progress.json', output/f'progress-attempt-{attempt-1}.json')
        meta = previous
        meta['resumed_utc'] = datetime.now(timezone.utc).isoformat()
        meta.pop('failed_command',None)
        meta.pop('exit_code',None)
    meta['attempt'] = attempt
    meta['pid'] = os.getpid()

    def save():
        meta['last_check_utc'] = datetime.now(timezone.utc).isoformat()
        (output/'progress.json').write_text(json.dumps(meta, indent=2)+'\n')

    def run(name, command, cwd=ROOT, env=None):
        meta['stage'] = name
        meta['commands'].append(dict(name=name, argv=[str(v) for v in command]))
        save()
        log_path = output/(('attempt-'+str(attempt)+'-' if attempt>1 else '')+name+'.log')
        with log_path.open('x') as log:
            result = subprocess.run([str(v) for v in command], cwd=cwd, env=env,
                                    stdout=log, stderr=subprocess.STDOUT)
        if result.returncode:
            meta.update(stage='failed', failed_command=name, exit_code=result.returncode)
            save()
            raise SystemExit(f'{name} failed: {log_path}')

    prefix = output/'c-install'
    ffmpeg = output/'ffmpeg-source'
    sdk = output/'sdk-source'
    if args.frontend_oracle:
        parent=args.frontend_oracle.resolve()
        prior=json.loads((parent/'progress.json').read_text())
        assert prior['stage']=='complete' and prior['ffmpeg_revision']==FFMPEG_REVISION
        assert prior.get('parser_payload_skip', False) == args.parser_payload_skip
        for name,expected in prior['artifacts_sha256'].items():
            assert hashlib.sha256((parent/name).read_bytes()).hexdigest()==expected, name
        for name in ['sdk-source','c-install','ffmpeg-source']:
            (output/name).symlink_to(parent/name,target_is_directory=True)
        meta['frontend_parent']=str(parent)
        meta['frontend_parent_progress_sha256']=hashlib.sha256((parent/'progress.json').read_bytes()).hexdigest()
        meta['verified_parent_artifacts_sha256']=prior['artifacts_sha256']
        meta['sdk_patches_sha256']=prior['sdk_patches_sha256']
        meta['ffmpeg_patches_sha256']=prior['ffmpeg_patches_sha256']
        meta['extra_ffmpeg_patches_sha256']=prior.get('extra_ffmpeg_patches_sha256', {})
        save()
    if not args.resume_frontends and not args.frontend_oracle:
        run('verify-reference', [sys.executable, ROOT/'tools/verify-reference.py'])
        sdk = output/'sdk-source'
        shutil.copytree(ROOT/'reference/SVT-JPEG-XS', sdk,
                        ignore=shutil.ignore_patterns('.git','.jj','.workongoing'))
        patches = sorted((ROOT/'reference/patches').glob('*.patch'))
        if len(patches) != 3:
            raise ValueError('review the explicit oracle patch inventory')
        meta['sdk_patches_sha256'] = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in patches}
        for i, patch in enumerate(patches):
            run(f'sdk-patch-{i}', ['patch','--batch','--forward','--fuzz=0','-p1','-i',patch], sdk)
        prefix = output/'c-install'
        run('sdk-configure', ['cmake','-S',sdk,'-B',output/'sdk-build','-G','Ninja',
            '-DCMAKE_BUILD_TYPE=Release','-DBUILD_SHARED_LIBS=ON','-DBUILD_APPS=OFF',
            '-DBUILD_TESTING=OFF',f'-DCMAKE_INSTALL_PREFIX={prefix}'])
        run('sdk-build', ['cmake','--build',output/'sdk-build','--parallel',args.jobs])
        run('sdk-install', ['cmake','--install',output/'sdk-build'])
        pcs = list(prefix.glob('lib*/pkgconfig/SvtJpegxs.pc'))
        if len(pcs) != 1:
            raise ValueError('expected one installed SDK pkg-config record')
        libdir = pcs[0].parent.parent
        shared = libdir/'libSvtJpegxs.so'
        if not shared.is_file():
            raise ValueError('missing shared C SDK')
        ffmpeg = output/'ffmpeg-source'
        # These are freshly created oracle sources. Trust only this exact path on
        # filesystems that map new files to a different uid (e.g. NFS).
        if output.stat().st_uid != os.getuid():
            run('trust-oracle-path', ['git','config','--global','--add','safe.directory',ffmpeg])
        run('ffmpeg-clone', ['jj','git','clone','--branch','release/8.1','--depth','1',
                            'https://github.com/FFmpeg/FFmpeg.git',ffmpeg])
        (ffmpeg/'.git/info/exclude').open('a').write('\n.workongoing\n')
        (ffmpeg/'.workongoing').write_text(datetime.now(timezone.utc).isoformat()+' framework-oracle explicit-patches\n')
        run('ffmpeg-pin', ['jj','new',FFMPEG_REVISION,'-m','Pinned JPEG XS framework oracle'], ffmpeg)
        plugin_patches = sorted((ROOT/'reference/SVT-JPEG-XS/ffmpeg-plugin/8.1').glob('*.patch'))
        if len(plugin_patches) != 15:
            raise ValueError('review pinned FFmpeg integration patch inventory')
        meta['ffmpeg_patches_sha256'] = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in plugin_patches}
        for i, patch in enumerate(plugin_patches):
            run(f'ffmpeg-patch-{i:02}', ['patch','--batch','--forward','--fuzz=0','-p1','-i',patch], ffmpeg)
        if args.parser_payload_skip:
            extra = ROOT/'reference/ffmpeg-patches/0001-skip-payload-with-lcod.patch'
            meta['extra_ffmpeg_patches_sha256'] = {extra.name: hashlib.sha256(extra.read_bytes()).hexdigest()}
            save()
            run('ffmpeg-payload-skip', ['patch','--batch','--forward','--fuzz=0','-p1','-i',extra], ffmpeg)
        run('ffmpeg-snapshot', ['jj','describe','-m','test: pinned SDK JPEG XS integration patches'], ffmpeg)
    pcs = list(prefix.glob('lib*/pkgconfig/SvtJpegxs.pc'))
    if len(pcs)!=1:
        raise ValueError('expected one installed SDK pkg-config record')
    libdir = pcs[0].parent.parent
    shared = libdir/'libSvtJpegxs.so'
    if args.resume_frontends:
        prior = output/f'prior-frontend-artifacts-{attempt}'
        prior.mkdir()
        for file in [ffmpeg/'ffmpeg',ffmpeg/'ffprobe',output/'bridge-build/libzenjpegxs-framework.so']:
            if file.is_file():
                shutil.copy2(file,prior/file.name)
    env = os.environ.copy()
    env['PKG_CONFIG_PATH'] = str(pcs[0].parent)+os.pathsep+env.get('PKG_CONFIG_PATH','')
    if not args.frontend_oracle:
        run('ffmpeg-configure', [ffmpeg/'configure','--disable-everything','--disable-autodetect',
        '--disable-doc','--disable-debug','--disable-network','--enable-ffmpeg','--enable-ffprobe',
        '--enable-libsvtjpegxs','--enable-decoder=libsvtjpegxs,rawvideo',
        '--enable-encoder=libsvtjpegxs,rawvideo,wrapped_avframe',
        '--enable-parser=jpegxs','--enable-demuxer=mov,matroska,mpegts,image_jpegxs_pipe,rawvideo',
        '--enable-muxer=mp4,mov,matroska,mpegts,image2,image2pipe,rawvideo,framecrc',
        '--enable-protocol=file,pipe','--enable-filter=buffer,buffersink,format,null,scale',
            '--enable-swscale',f'--extra-ldflags=-Wl,-rpath,{libdir}'], ffmpeg, env)
        run('ffmpeg-build', ['make',f'-j{args.jobs}'], ffmpeg, env)
    run('ffmpeg-required-demuxer', [ffmpeg/'ffmpeg','-hide_banner','-demuxers'])
    feature_log = output/(('attempt-'+str(attempt)+'-' if attempt>1 else '')+'ffmpeg-required-demuxer.log')
    if 'jpegxs_pipe' not in feature_log.read_text():
        raise ValueError('required JPEG XS pipe demuxer is not built')
    run('bridge-configure', ['cmake','-S',ROOT/'tools/framework-ffi','-B',output/'bridge-build',
        '-G','Ninja','-DCMAKE_BUILD_TYPE=Release',f'-DXS_REFERENCE={sdk}',
        f'-DXS_RUST_LIBRARY={library}',f'-DXS_C_LIBRARY={shared}'])
    run('bridge-build', ['cmake','--build',output/'bridge-build','--parallel',args.jobs])
    artifacts = [ffmpeg/'ffmpeg',ffmpeg/'ffprobe',shared,output/'bridge-build/libzenjpegxs-framework.so']
    meta['artifacts_sha256'] = {str(p.relative_to(output)):hashlib.sha256(p.read_bytes()).hexdigest() for p in artifacts}
    meta['stage']='complete'
    save()
    if not args.frontend_oracle:
        (ffmpeg/'.workongoing').unlink()
    print(json.dumps(meta, indent=2))


if __name__ == '__main__':
    main()
