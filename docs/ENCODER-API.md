# Encoder API and migration

This page describes the implemented native API. The
[revised budget/job/session proposal](ENCODER-API-DESIGN.md) describes the target
shared API and explicitly marks unimplemented contracts.

`EncoderConfig` contains reusable coding settings. The zenpixels
`ImageView` supplies dimensions, sampling, precision and strides.
Creating settings, a job or a lazy `Encoder` allocates no image storage and
starts no worker threads. Executor creation validates static policies and can
fail. Validation that depends on image geometry happens
when an image is admitted.

## One image

```rust
use jpeg_xs::EncoderConfig;
use jpeg_xs::zenpixels::{ImageView, PixelFormat, PixelView};

let bytes = [128u8; 64 * 64 * 3];
let format = PixelFormat::RGB8_SRGB;
let pixels = PixelView::new(&bytes, 64, 64, 64 * 3, &format)?;
let (frame, context) = EncoderConfig::new().with_target_bits_per_pixel(4.0)
    .encode(ImageView::from_primary(pixels))?;
```

Settings are owned, `Clone + Send + Sync`, and independent of any input lifetime.
Clone them for separate operations. Defaults select 4 bits per luma pixel,
H5/V2, 16-row slices, the LowLatency schedule and available worker parallelism.
Use `with_threads(1)` for an explicit single-worker budget. BPP is a rational
native rate target, not a calibrated perceptual quality score.

`with_target_bits_per_pixel(4.0)` is also available as `with_bpp(4.0)`.
Both accept fractional values such as `2.5`, rounding to the nearest millionth
of a bit before reducing to the native u32 ratio. For an exact rational target,
use `with_target_bits_per_pixel_ratio(5, 2)`. Nonpositive, nonfinite and
unrepresentable values fail before execution. An explicit target is never
silently ignored when exact lossless is requested.

Configuration fields are private. Builders update one authoritative setting per
concern; `OutputBudget` and the selection enums are non-exhaustive so new
implemented modes can be added later. The default budget is `Automatic`: 4 bpp
for lossy coding, actual size for exact lossless. The last rate setter wins.

```rust
let settings = EncoderConfig::new().with_fixed_frame_bytes(8192);
let lossless = EncoderConfig::new().with_lossless(true).without_rate_target();
```

`with_fixed_frame_bytes` includes the complete codestream and padding. It is
not a byte ceiling. A maximum-size adaptive mode is not exposed. Unconstrained
lossy coding and exact lossless with an explicit finite budget currently return
`UnsupportedConfiguration`; they are not accepted and then ignored.
Invalid settings and configuration-dependent restrictions still fail, including
unsupported dimensions, wavelet levels and RCT schedules.

## Repeated frames and output reuse

```rust
let mut encoder = settings.job().encoder()?;
let mut output = jpeg_xs::EncodedFrame::default();
for image in images {
    let context = encoder.encode_into(image, &mut output)?;
    consume(&output.data, &context);
}
```

The executor is lazy. `layout()` returns `None` before the first admitted image.
Matching frames reuse the native session, transform storage and workers. A change
in geometry, sampling, precision or input bit alignment creates a new native
session. Changed data pointers or strides do not require a new session.
Failed admission preserves the previous session. Every `encode_into` error
clears both output lengths while retaining their capacities.

The executor has immutable coding settings. Create another job when those
settings change. Its methods take `&mut self`, so independently timed operations
use separate executors. This API is synchronous; a job is not a background queue.

## Input storage

Use `ImageView::from_primary` with a `PlanarView` or `PixelView`. Typed
packed RGB, RGBA and three or four generic components go directly to the
transform input. The encoder reads planar data by role with each plane's
sampling and stride. For externally tagged RGB, straight and premultiplied
alpha codes are preserved. These native APIs work with `no_std + alloc`.

Native input needs identity orientation, one slab per component, uniform
integer precision from 8 through 14 bits, and uniform placement in the
sample word. Code precision comes from the descriptor. Typed LSB and MSB
inputs ignore storage padding in lossless and lossy modes. Start subsampled
crops on the chroma grid. Encode returns a zenpixels `stream::FrameInfo`
for both packed and planar input. Store it beside the bytes to retain
color, range, diffuse white, HDR metadata, provenance and planar chroma siting.

## Decode

`Decoder::decode` returns an owned `PlanarBuf` and the decoded size and byte
count. `Decoder::decode_into` fills a caller's `PlanarViewMut` in place.
Use `Decoder::plane_format` for per-plane format and `Decoder::layout` for
dimensions. Unspecified 4:4:4 components use indexed generic roles.

`Decoder::decode_with_context` and `Decoder::decode_into_with_context` accept the exact packed or planar
`FrameInfo` returned by encode. The context describes the coded geometry,
including when requesting a proxy. Decoder settings select output word packing.
Pass the resulting planar `as_view()` into `ImageView::from_primary` to
preserve its interpretation on re-encode. [RFC 9134, §3.3](https://www.rfc-editor.org/rfc/rfc9134.html#section-3.3)

Typed decode rejects mixed-depth streams. Inspect the header with
`component_bit_depth` and explicitly use `decode_raw` for reference
diagnostics where first-component scaling is intended. The `raw` module also
provides fixed-geometry C reference controls for the CLI and oracle tools.

## Ordered packets and V210

`encoder.packets(image)` returns a borrowed packet encoder and the frame
context. It requires a complete borrowed input. `PacketDecoder` writes
per-component strips into borrowed zenpixels plane views.

Use `encode_v210` or `packets_v210` to borrow V210 byte groups. Select
`DecoderOutputFormat::PackedV210` and use `decode_v210` or
`decode_packets_v210` for output. V210 strides count bytes. The zenpixels
equivalent is planar 10-bit 4:2:2. See [packet semantics](PACKET-API.md).

## Checked declarations and frame rate

`with_profile(ProfileSelection::Automatic)` selects a supported named profile
only when its input/tool/slice constraints fit, otherwise codeword zero
(unrestricted). This supported subset does not include every newer or Light
family. The default raw-mode-enabled configuration currently falls back to
unrestricted. `ProfileSelection::Unrestricted` is explicit;
`Require(Profile::High444_12)` rejects incompatible inputs instead of writing a
misleading declaration. This validates supported syntax/tool constraints, not a
complete decoder-buffer-model certification.

`with_level(LevelSelection::Automatic)` uses picture size and declared sample
rate. With no frame rate, no named rate level is claimed; the sublevel still
uses actual rounded frame bytes. Explicit `Unrestricted` emits Plev zero.
`Require(Level::L4k2)` requires a frame rate and rejects exceeded bounds.

```rust
let job = EncoderConfig::new().job()
    .with_frame_rate(jpeg_xs::FrameRate::new(60000, 1001)?);
let mut encoder = job.encoder()?;
```

This is a declaration for level admission, not I/O pacing. For field-coded input
use field rate and the actual field geometry. Timing supplied by a future media
adapter must agree with the declaration.

`with_transform(ColorTransform::ReversibleRgb)` names the existing RGB transform;
`with_color_transform(true)` remains its boolean convenience. No nonlinear or
Bayer transform setter is exposed until the forward path is implemented.

`jpeg_xs::native` exposes the borrowed/native execution types. Its explicit
`raw::EncoderSessionConfig` retains the reference parameters and unchecked
codeword overrides used by existing integration/oracle controls. It is not the
checked factory policy. The root exports remain during this unpublished review.

## Rate semantics and future extension points

The current lossy BPP setters select a **fixed codestream size**, including
headers and padding, rounded to bytes. They are not a maximum-size request.
An automatic lossless budget emits actual size. Explicit finite budgets combined
with lossless are preserved and refused until supported. Application allocation
or output limits are separate from a compression rate target.

Future extensions should preserve these distinctions rather than silently
changing the existing setters:

- **Output budget:** fixed BPP, exact bytes per frame, an upper byte bound, and
  unconstrained output are distinct policies. Fixed BPP, exact frame bytes and the
  lossless variable-size path are implemented. An upper-bound mode needs rate
  allocation/packing support and correct header lengths; stripping trailing
  zero bytes is not a valid implementation.
- **Fidelity:** losslessness and transform/sample precision are separate from
  output budgeting. An unconstrained budget alone must not claim exact pixels.
  An explicit byte ceiling is an error boundary, not permission to change a
  requested fidelity contract.
- **Latency and layout:** rate-allocation buffer allowance in lines is distinct
  from thread count and CPU scheduling. Future column geometry and existing
  slice height belong to coding/layout controls, with truthful latency and
  resource admission.
- **Band weighting:** visual/PSNR policies and explicit per-band gains/priorities
  need a dedicated validated setting. The current coefficient quantizer choice
  is not a generic quality scale.
- **Input and transform capabilities:** expanded precision, monochrome encoding,
  Bayer/CFA transforms and nonlinear transforms need explicit capability and
  interpretation validation. Some related decoding tools
  already exist; that does not establish encoding support.
- **Temporal sessions:** future temporal coding needs persistent frame history,
  refresh/reset behavior and configuration epochs through the media session
  contracts. Reusing workers for independent images does not provide temporal
  coding. Automatic geometry replacement in the current image executor must
  not silently carry dependent-frame history across a configuration change.

These are design extension points, not new API signatures or implemented modes.
When extending the typed output-budget setting, retain one authoritative rate policy;
do not leave conflicting floating-point, rational and byte targets active.

## Relationship to zencodec

The native API follows the Config → Job → Executor ownership and input-binding
split in the inspected [zencodec design](https://github.com/imazen/zencodec/blob/1fb997bb88e7405e6a315bf1f0b22f71e99be272/docs/DESIGN.md).
The optional `zencodec` feature now implements shared image jobs; `media` adds
bounded complete-frame sessions over canonical planes. See the
[shared integration guide](SHARED-CODEC-API.md) for implemented contracts and
qualification. Native `ImageView` borrows codec planes without introducing
these dependencies. Workspace accounting, full progress reporting and additional
metadata/policy requirements remain explicitly unqualified or refused.

## Validation

The [dated receipt](../benchmarks/encoder_api_2026-11-10.json) records native
x86/ARM64 C byte controls, workspace tests, no_std API selection, Rust 1.89
compilation, packet abort/retry and error/output recovery checks. Heaptrack
records zero extra allocations across nine additional frames for both schedules
at one/four workers. These are correctness/allocation checks, not new throughput
or end-to-end latency measurements. The complete upstream case matrix was not
rerun for this API-only refactor.

The [numeric-rate refresh](../benchmarks/encoder_rate_api_2026-11-10.json)
records the explicit rate name, floating-point alias, exact-ratio builder and
conversion/error controls: 51 product units in the Linux workspace gate, seven
no_std API tests, two focused native macOS ARM64 rate tests, and Rust 1.89 checks.

The typed-budget refresh adds independent C decoder checks for strict declaration
changes, exact-frame-byte C controls, explicit unsupported-policy errors and
frame-rate/byte-rounded level admission. A wide V0 lossless sign-coded regression
fails before the packet-length fix and decodes exact pixels afterward.

The [checked-policy receipt](../benchmarks/checked_encoder_api_2026-11-10.json)
records 59 native product tests on Linux and macOS ARM64, 14 no_std API tests,
exact-byte and strict-declaration C controls, Rust 1.89 checks and a fresh
zero-additional-allocation job-API control for both schedules at one/four workers.
The remaining modes and broader shared integration goals are tracked in
[future goals](https://github.com/imazen/zenjpegxs/issues/5).
