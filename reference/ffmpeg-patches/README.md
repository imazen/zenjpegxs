# Explicit FFmpeg integration updates

`0001-skip-payload-with-lcod.patch` applies after the 15 pinned FFmpeg 8.1
integration patches. It carries the parser payload-skip change from
[SVT commit ecfcab1c0c300d56a77f49e7e6f5d1958c838f5d](https://github.com/OpenVisualCloud/SVT-JPEG-XS/commit/ecfcab1c0c300d56a77f49e7e6f5d1958c838f5d)
without modifying the pristine SDK tree or replacing its other patches.
The resulting parser is identical to applying the updated upstream ninth patch
and the other 14 pinned patches to FFmpeg
`a35157abb96167fd7308edc92b55408d5bb084b0`.

Only header bytes through Lcod are parsed individually. Once its validated frame
length is known, the remaining payload span is counted arithmetically. The
existing malformed-header fallback remains. Source copyrights and licensing
follow the upstream integration patch and FFmpeg parser.

Use `just framework-payload-skip OUTPUT RUST_LIBRARY` to build this variant.
The original `framework-oracle` recipe remains the pinned control. The builder
records the extra patch hash and rejects reuse/resume across differing parser
variants. Native Rust PacketFramer already uses payload lengths; this patch
changes the separately built FFmpeg frontend, not the Rust framing algorithm.

On 2026-11-09, the updated frontend passed all 22 generated codec/container
interoperability cases (8–14 bit RGB/YUV and 8–12 bit alpha variants), including
MP4, Matroska and MPEG-TS controls with the independent C decoder and private
Rust bridge. Eight open-pipe MP4/Matroska frame-boundary checks also pass.
These are buffering/pixel controls, not a numeric latency or throughput claim.
The [receipt](../../benchmarks/ffmpeg_payload_skip_i270_2026-11-09.json) preserves
source/patch/binary hashes and full artifact paths. Build: 34s, peak RSS 0.73 GiB;
interop gate: 1s, peak RSS 0.03 GiB; live gate: 1s, peak RSS 0.02 GiB, each under
run-heavy with an 8 GiB cap and P-cores 0–3.
