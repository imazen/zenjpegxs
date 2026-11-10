# Framework and container integration

The current independently tested frontend is FFmpeg 8.1, pinned at
[a35157abb96167fd7308edc92b55408d5bb084b0](https://github.com/FFmpeg/FFmpeg/commit/a35157abb96167fd7308edc92b55408d5bb084b0),
with the SDK's fifteen explicit integration patches. The C SDK uses the same
pinned source and three explicit oracle patches as the codec tests. Neither
pristine SDK source nor an installed FFmpeg is modified.

The [native container tool](../tools/media-gate/README.md) writes fragmented MP4,
Matroska and single-program MPEG-TS. Its MP4/Matroska readers use zencodec SansIO
range drivers, with a bounded compressed replay window for pipe input. MPEG-TS
muxing follows the C integration's stream type and descriptor mapping. Native
MPEG-TS demux is not implemented. MP4/Matroska muxing explicitly publishes each complete frame. Separate live
mux/demux processes deliver each frame before requesting another, with both
pipes open; independent C probes and decodes check all eight captured prefixes
of a four-frame YUV422 10-bit fixture. See the
[live receipt](../benchmarks/container_live_2026-11-09.json). The 22-case
container matrix also passes on these muxers. Blocking pipe reads fulfill only
the parser minimum, avoiding a speculative read into the next frame. These
controls establish buffering behavior, not a measured latency comparison.

The [private frame ABI](../tools/framework-ffi/README.md) lets the unchanged C
frontend call Rust through a bounded worker queue. Core Rust has no C dependency.
The bridge retains C SDK headers, configuration/allocation helpers and the
frontend's muxers/demuxers. It accepts frame-mode clients; the native Rust ordered
packet API is the separate incremental path. This test/tool interface does not
establish every C SDK infrastructure contract.

## Measured correctness controls

The [2026-11-09 receipt](../benchmarks/framework_interop_2026-11-09.json) passes
22/22 generated configurations, each with four changed/repeated 64×48 frames:
RGB, 4:2:0, 4:2:2 and 4:4:4 at 8/10/12/14 bits; 4:4:4:4 and 4:2:2 plus alpha
at the frontend's supported 8/10/12-bit precisions.

- FFmpeg's C and Rust backends produce exactly the native Rust codestreams.
- Both backends decode native codestreams and native MP4/Matroska/MPEG-TS files
  to exactly the native Rust pixel controls.
- Independent C ffprobe checks JPEG XS identification, dimensions, pixel format
  and all four packets in each native container.
- Rust demuxes FFmpeg-produced MP4/Matroska files without changing a byte.
- FFmpeg-produced containers also decode correctly through the Rust frame ABI.

All 176 Rust frontend processes retain execution receipts: 88 encoder and 770
decoder frame calls. Decoder totals include frontend probing, beyond the four
frames delivered per process. Source and binary hashes, raw results and an
archived source snapshot are retained. Resource receipt:

```text
run-heavy: done rc=0 8s | peak-RSS 0.03GiB | min-avail 48839MiB | peak-load 0.89
```

Native ARM container controls also pass changed/repeated frame preservation,
truncation rejection, and delivery before input EOF under one-byte, seven-byte
and ordinary reads. Strict tool Clippy passes. These are additional generated
fixtures, not the upstream SDK sample pack or a changing-video latency cohort.
No frozen upstream expectation is replaced by these controls.

## Reproduction

On an eligible idle host, use `just framework-oracle output rust_library` with
an immutable `zenjpegxs-test-ffi` static library, then `just media-reference`,
`just media-build` and `just framework-test oracle media_binary new_output`.
Every output directory is fresh. A named `cases` subset is explicit in its
receipt; omitting it runs all 22 cases. The builder can resume a frontend build
with `--resume-frontends`, preserving prior logs, metadata and binaries.

The builder verifies that the required JPEG XS pipe demuxer was actually built;
FFmpeg's configure selector is `image_jpegxs_pipe`, while its runtime name is
`jpegxs_pipe`. The first attempt without that component remains a failed control.

## Still required

- Frame/packet latency against C under the same pacing, CPU budget and stalls.
- Measured native container processing overhead against C.
- GStreamer/MTL latency and stall controls, plus MTL interlaced/lossless cases.
- Lossless/proxy/interlaced framework controls and the other C-supported FFmpeg
  versions. Only FFmpeg 8.1 is established by this receipt.
- Final memory/corruption refreshes for the new bridge and batch packet paths.

## GStreamer progressive controls

The SDK-pinned GStreamer source `8ca913845a142ebbea86eede74292d840f12a046`
builds in a private install tree. Its nine advertised progressive YUV format/
depth combinations pass C/Rust encode, decode and combined pipeline controls: 
4:2:0, 4:2:2 and 4:4:4 at 8/10/12 bits. Each case carries four changed/repeated
64×48 frames. Encoder bytes and decoded pixels match the native controls.
The [receipt](../benchmarks/gstreamer_interop_2026-11-09.json) records actual Rust
execution separately. This plugin uses blocking frame calls; MTL callback and
latency controls remain separate.

Source preparation uses the pinned archive from the
[official GStreamer mirror](https://github.com/GStreamer/gstreamer/tree/8ca913845a142ebbea86eede74292d840f12a046).
Meson runs with system build tools so an optional user-installed pre-commit
hook installer does not try to modify an archive without Git metadata. Prior
failed setup logs are preserved on resume. Installed system GStreamer is not changed.

Both advertised interlaced field orders also pass all nine format/depth cases:
18/18 configurations, four frames/eight fields each. Rust encoder bytes and
standalone/combined decoder pixels match separate C backend executions. The
54 Rust processes record 288 encoder and 288 decoder field calls. Full output
lengths and minimum per-process field counts are asserted. See the
[interlaced receipt](../benchmarks/gstreamer_interlaced_2026-11-09.json).
`tools/test-gstreamer-oracle.py --mode tff` or `--mode bff` selects the field
order explicitly. The progressive default and its native goldens are unchanged.

## MTL kernel-socket transport

The pinned MTL26.09 library and SDK plugin pass all nine advertised progressive
formats over actual ST2110-22 UDP loopback: YUV4228/10/12, YUV4208,
YUV44410/12, GBR10/12 and the ten-bit MSB16LE carrier. Each case has four changed/
repeated 192×128 frames at 4bpp. The unchanged C transport minimum rejects the
smaller 64×48 fixture, so the gate uses the larger valid geometry.

C and Rust reproduce every native pixel byte. Separate compressed-output runs
also reproduce every native codestream byte after packetization/depacketization.
All 36 transport processes pass. The 18 Rust processes record 72 encoder and 36
actual decoder calls through the plugin callback path; compressed bypass uses
no decoder. The [receipt](../benchmarks/mtl_interop_2026-11-09.json) retains binary,
source and artifact identities, with reproduction in the
[MTL gate](../tools/mtl-gate/README.md).

Both backends use the same explicit kernel-only EAL control with ordinary
bounded memory, without PCI devices, hugepage reservation or NIC rebinding.
Hardware DPDK transport, interlaced/lossless MTL behavior, stalls and latency
remain unqualified. Original NIC-backed tests are not replaced. The retained
loopback NUMA fallback and early session-type diagnostics are not suppressed.

```text
run-heavy: done rc=0 55s | peak-RSS 0.08GiB | min-avail 48703MiB | peak-load 0.53
```
