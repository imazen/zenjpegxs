# Shared codec and media contracts

The `zencodec` feature implements the shared encoder traits on `jpeg_xs::EncoderConfig`
and provides `jpeg_xs::codec::DecoderConfig`. The `media` feature also provides bounded
complete-frame video sessions. This release uses the published zencodec 0.2,
zencodec-media 0.1, zencodec-io 0.1, zenmeta 0.1 and zenpixels 0.6 crates. Historical
design documents may cite the inspected pre-publication compatibility snapshot; those
citations describe review provenance, not current dependency pins. The native planar
and packet APIs remain usable without these optional dependencies.
Registration uses `image/jxsc` for raw codestreams, with preferred extension
`.jxsc` and the existing `.jxs` spelling accepted as an alias. `image/jxs`
describes a boxed file; it is a separate format. See the
[IANA codestream registration](https://www.iana.org/assignments/media-types/image/jxsc)
and [boxed-file registration](https://www.iana.org/assignments/media-types/image/jxs).

```rust,ignore
use jpeg_xs::EncoderConfig;
use zencodec::{encode::EncodeJob, decode::DecoderConfig as _};

let settings = EncoderConfig::new().with_lossless(true);
let encoded = settings.shared_job().encode(pixels)?;
// No-transform JPEG XS does not identify R/G/B component roles. This assertion
// must come from the application or enclosing container, never a format guess.
let decoded = jpeg_xs::codec::DecoderConfig::default()
    .with_rgb_components()
    .decode(encoded.data())?;
```

## Image interpretation and admission

The shared packed route accepts RGB and straight RGBA at 8 bits and at 9–14
bits in LSB- or MSB-packed U16. High-depth incremental decode buffers the
compressed frame before emitting rows. Use the native or media route for
subsampled signals. An untransformed three/four-component stream needs
`with_rgb_components`; transformed RGB is identified from its header.

Raw codestreams carry sample codes and precision. Supply
`with_source_color` to attach external transfer, primaries, range, HDR
metadata and origin. Untagged high-depth output has an unspecified active
color space. Incompatible ICC classes, a YUV matrix for RGB and mismatched
external precision are rejected. The HDR packed encoder returns a zenpixels
`stream::FrameInfo<'static>` in `EncodeOutput::extensions()` for callers to
retain alongside the bytes. Pass it to `DecoderConfig::with_frame_context`
to restore its active color, origin, HDR metadata, reference white and HLG
rendering conditions. The packed declaration describes decoded sample codes
in LSB-aligned words. For HDR, best-effort job metadata can fill missing
content-light, mastering-display and diffuse-white facts if its CICP is
absent or matches the active signal. The view supplies active color and takes
precedence for those fields. Its origin stays separate. The same extension
carries descriptive HDR metadata attached to SDR pixels.
[RFC 9134, §3.3](https://www.rfc-editor.org/rfc/rfc9134.html#section-3.3)

Media decoding resolves the container CICP claim against any explicit source
context. It carries that claim on the frame alongside its active color space.
The media track contract carries CICP. Retain diffuse white, mastering display
and content light through the external context wherever the track carrier
cannot represent them. The native planar frame description carries all three.

`shared_job` retains Pulse and resource limits. Width, height, pixels, frame count,
total pixels, input bytes and completed encoded-output limits are checked.
Sequential policy selects one native worker. A requested memory cap is explicitly
refused: native workspace accounting is not qualified. No memory-bound capability
is advertised. Allocations controlled by the adapter are fallible.

Shared encode bakes a pending orientation from the pixel view or job metadata.
Matching tags are applied once. Different nonidentity tags and nonidentity
orientation under `PreserveStored` fail before encoding. Checked retention
accepts an empty filtered record after an explicitly authorized orientation
bake. A nonempty retention request needs a codestream carrier.
`plan_encode` reports complete-raster acquisition, output at finish, absent
color carriers and the job's declared spatial transform. Supply the job
orientation to plan for rotated dimensions. The declaration has no pending
view orientation, so encode also checks the actual view and effective dimensions.

## Incremental decoding

`DecodeJob::dyn_incremental_decoder` uses native slice reconstruction for fixed-rate
8-bit streams whose components supply the same row ranges. Header geometry is
admitted before native frame allocation. This route reuses strided component
strips and interleaves directly into the sink. Wide, exact lossless and
component-dependent decompositions retain the compressed frame and use native
frame decode. Both routes preserve one-shot pixels, support arbitrary byte chunks and
write final rows through caller-owned, strided sink buffers. The packet bound is
64 MiB. Whole-frame transforms may defer rows until the final slice.

Cancellation is checked around native calls and adapter row/buffer boundaries,
including after successful sink callbacks. A single native call is not preempted.
Errors retain their original native cause, and erased incremental sessions enforce
terminal failure and stable completion. This is functional cancellation evidence,
not a measured wall-clock responsiveness or streaming-latency claim.

## Checked operations

`DecodeRequest::start_controlled` works through a registered `CodecSet`.
The decoder establishes geometry and the actual output descriptor, then suspends
before native reconstruction or sink effects. Repeated steps retain that exact
boundary; only a matching adoption reply resumes the operation. Unknown color
remains unknown in these final facts. A required descriptor can refuse it before
output. The ordinary step API refuses controlled execution instead of silently
adopting interpretation.

The supplied `StorageBudget` admits retained compressed header/frame copies,
including simultaneous old/new allocations while growing. This allowance excludes
native framing/reconstruction and transient packing scratch; it is not the
unqualified `max_memory_bytes` cap. Tests check zero-budget refusal before sink
work, release after drop, one-shot pixels, and rows before EOF on a multi-slice
fixed-rate frame. Lossless still waits for the complete compressed frame.

## Video sessions

`codec::media::VideoEncoder` and `VideoDecoder` implement zencodec-media send/receive.
An immutable `FrameInterpretation` supplies the epoch's geometry, component roles,
sampling, code depth/placement and color facts. Each submitted frame/header must
agree. Supported routes include planar RGB/RGBA and YUV420/422/444 at 8–14 bits;
unsupported layouts refuse explicitly. High-depth input codes are normalized from
their declared placement; output restores that placement exactly.

Sessions retain native execution state, publish at most one queued result, and
return `ReceivePending` without taking another input when output is waiting.
Packets are independently decodable, with unchanged timestamps/durations and no
lookahead. Retained frame owners remain valid across reset and decoder drop.
Session errors are terminal; decoder reset clears that state. These are
complete-frame sessions: slice-packet publication remains the native API.
No container I/O, audio codec or alternate-codec transcode is added here.

## Qualification

The [dated receipt](../benchmarks/shared_contracts_2026-11-10.json) records
59 product units plus 12 image and 3 media integration tests on Linux and native
macOS ARM64, the same integration tests with product std disabled, strict Clippy,
docs, WASM compilation and Rust 1.89 checks. These are separate execution counts.

`just shared-contract-test` runs the current image and media testkits. Image
checks cover pixel/cross-path equivalence, orientation, metadata privacy,
capability/fidelity honesty, color context, typed errors, truncation, incremental
chunking/cancellation and a sink-triggered timeout regression. A larger fixture
admits the unchanged fidelity checks: the native encoder refuses the testkit's 40x24 RGBA image
at its fixed 4-bpp default. HDR sample and metadata preservation is exercised
with explicit external context. The raw encoder advertises no in-band HDR
metadata capability.

The video matrix exercises 16 combinations: RGB, RGBA, YUV422 and YUV420 at
8/10/12/14 bits, with padded rows and high-bit code placement. Both session
contract checks run, and all 48 explicit changing-frame encodes are independently
C-decoded and compared to source component codes. This does not measure latency,
refresh the upstream external-media suite, or qualify every malformed stream.
