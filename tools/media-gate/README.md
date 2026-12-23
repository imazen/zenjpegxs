# JPEG XS container interoperability tool

Unpublished, safe Rust test/tool code. The codec's normal dependency graph does
not include these container dependencies or a C codec.

Prepare the pinned source-only dependencies with `scripts/fetch-media-deps.sh`,
then build with `just media-build`. Existing MP4/Matroska muxers come from
[zenmp4](https://github.com/imazen/zenavif/tree/711326a295f3eea707e175dcca53ba047fe5e921/zenmp4)
and [zenwebm](https://github.com/imazen/zenextras/tree/eda87e5a4c0d4b68cee25b13cbf0cb3ab5b51b28/zenwebm),
using their shared [zencodec-media contracts](https://github.com/imazen/zencodec/tree/1fb997bb88e7405e6a315bf1f0b22f71e99be272/zencodec-media).
The pins use compatible optional-call-control contracts and the reviewed
[MP4 ready-fragment](https://github.com/imazen/zenavif/pull/83) and
[Matroska cluster-publication](https://github.com/imazen/zenextras/pull/58) APIs.
The media gate pins zencodec and zenpixels together; see the
[contract review](../../docs/PIXEL-AND-ENCODER-CONTRACTS.md).
No dependency checkout is edited by the tool. These pinned source-only container dependencies are outside the publishable `jpeg-xs` dependency graph: zenmp4/zenwebm are unpublished, and their reviewed zenpixels 0.3-compatible pin is not available as a crates.io release. The published crate itself uses only published codec-ecosystem dependencies.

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

`-` selects stdin/stdout. Each complete frame explicitly publishes its fragment/cluster, and ready
container bytes are flushed immediately.
File demux uses range reads. Pipe demux retains a bounded 256 MiB compressed
replay window, allowing fragmented MP4 to revisit an `mdat` header; a farther
backward request fails. Live reads fulfill only the parser minimum, so a
complete frame does not wait for speculative input from the next frame.
It never spools an unlimited video. Each compressed
frame/header/slice also has a 256 MiB limit. Progressive MP4 with a trailing
index should use a seekable file source.

Frame rate is explicit. MP4 preserves the supplied rational clock. Matroska
uses the existing muxer's timestamp quantization policy; a rate such as 60 Hz
cannot be represented exactly on an integer nanosecond clock. MPEG-TS uses
90 kHz PTS and supports integer rates or the descriptor's 1000/1001 family.
No colour conversion is performed; absent colour metadata remains unspecified.

Give MP4 or Matroska an external CICP tuple when the input's sample
interpretation is known:

```sh
zenjpegxs-media-gate mux mp4 pq.jxs pq.mp4 25 1 --cicp 9 16 9 narrow
zenjpegxs-media-gate mux mkv hlg.jxs hlg.mkv 25 1 --cicp 9 18 9 full
```

These write MP4 `colr/nclx` or Matroska `Colour`. Retain diffuse white,
chroma siting, mastering display and content light separately because the
pinned track API carries only CICP. The MPEG-TS fixture path rejects
`--cicp`. The pinned MP4 reader recovers `jxsm` packets as opaque samples.
Use FFprobe to read its MP4 track color fields. Matroska demux reports the
external CICP on stderr. In both cases demux produces bare codestream bytes.

`fixture prefix format depth width height frames bpp` writes changing/repeated
planar raw inputs, Rust codestreams and native decoded controls for framework
tests. Formats are `rgb`, `420`, `422`, `444`, `444a`, `422a`; files are created
exclusively. RGB raw planes use FFmpeg's G/B/R order. Above 8 bits, samples are
little-endian, LSB aligned.

`just media-test` checks changed/repeated frame preservation, truncation errors,
and frame delivery before input EOF with one-byte, seven-byte and ordinary
reads. Independent FFmpeg byte/pixel/metadata checks are separate; these internal
round trips alone do not establish interoperability or latency.

`just container-live media oracle fixture output` tests separate mux/demux
processes with both pipes held open: every complete frame must emerge before the
next frame is supplied. C ffprobe and the C decoder check each captured prefix.
All eight MP4/Matroska frame-boundary assertions pass for the four-frame YUV422
10-bit control. The original 22-case FFmpeg/container matrix also passes with
these muxers. See the [receipt](../../benchmarks/container_live_2026-11-09.json).
This establishes buffering and correctness for those cases, not network latency.

The [2026-11-10 paired dependency refresh](../../benchmarks/contracts_2026-11-10.json)
passes the same 22 cases and eight open-pipe assertions with current inspected
zenpixels/zencodec main pins.
