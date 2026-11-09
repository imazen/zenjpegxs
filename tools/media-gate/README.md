# JPEG XS container interoperability tool

Unpublished, safe Rust test/tool code. The codec's normal dependency graph does
not include these container dependencies or a C codec.

Prepare the pinned source-only dependencies with `scripts/fetch-media-deps.sh`,
then build with `just media-build`. Existing MP4/Matroska muxers come from
[zenmp4](https://github.com/imazen/zenavif/tree/f29fd4d1ea0ad928164ca9a7dac9306fa7dcc305/zenmp4)
and [zenwebm](https://github.com/imazen/zenextras/tree/be6b1c41c0e43b73627dd62f53fa3af2d8aafc08/zenwebm),
using their shared [zencodec-media contracts](https://github.com/imazen/zencodec/tree/7cc3d3ec6b41103ee8398c30b1582ebdbb6df914/zencodec-media).
The pins keep the two existing muxers on compatible unpublished contracts.
No dependency checkout is edited by the tool.

```sh
zenjpegxs-media-gate mux mp4 input.jxs output.mp4 25 1
zenjpegxs-media-gate mux mkv input.jxs output.mkv 25 1
zenjpegxs-media-gate mux ts input.jxs output.ts 25 1
zenjpegxs-media-gate demux mp4 input.mp4 recovered.jxs
zenjpegxs-media-gate demux mkv input.mkv recovered.jxs
```

The input is concatenated complete JPEG XS codestreams. MP4 output is fragmented
and forward-only; Matroska output uses live clusters. Both use the C integration's
`jxsm` mapping (Matroska carries a VFW `BITMAPINFOHEADER`). The MPEG-TS muxer
writes a single JPEG XS video program with PAT/PMT, JPEG XS descriptors, PCR,
PTS and continuity counters. Its transport mapping follows the pinned SDK's
FFmpeg integration. Native MPEG-TS demux is not implemented here.

`-` selects stdin/stdout. Ready container bytes are flushed on each frame.
File demux uses range reads. Pipe demux retains a bounded 256 MiB compressed
replay window, allowing fragmented MP4 to revisit an `mdat` header; a farther
backward request fails. It never spools an unlimited video. Each compressed
frame/header/slice also has a 256 MiB limit. Progressive MP4 with a trailing
index should use a seekable file source.

Frame rate is explicit. MP4 preserves the supplied rational clock. Matroska
uses the existing muxer's timestamp quantization policy; a rate such as 60 Hz
cannot be represented exactly on an integer nanosecond clock. MPEG-TS uses
90 kHz PTS and supports integer rates or the descriptor's 1000/1001 family.
No colour conversion is performed; absent colour metadata remains unspecified.

`fixture prefix format depth width height frames bpp` writes changing/repeated
planar raw inputs, Rust codestreams and native decoded controls for framework
tests. Formats are `rgb`, `420`, `422`, `444`, `444a`, `422a`; files are created
exclusively. RGB raw planes use FFmpeg's G/B/R order. Above 8 bits, samples are
little-endian, LSB aligned.

`just media-test` checks changed/repeated frame preservation, truncation errors,
and frame delivery before input EOF with one-byte, seven-byte and ordinary
reads. Independent FFmpeg byte/pixel/metadata checks are separate; these internal
round trips alone do not establish interoperability or latency.
