# Encoder API and migration

This page describes the implemented native API. The
[revised budget/job/session proposal](ENCODER-API-DESIGN.md) describes the target
shared API and explicitly marks unimplemented contracts.

`EncoderConfig` contains reusable coding settings. `ImageRef` contains the
borrowed input: dimensions, sampling, precision and a stride for every plane.
Creating settings, a job or a lazy `Encoder` allocates no image storage and
starts no worker threads. Executor creation validates static policies and can
fail. Validation that depends on image geometry happens
when an image is admitted.

## One image

```rust
use jpeg_xs::{ColourFormat, EncoderConfig, ImageRef};

let plane = vec![128u8; 64 * 64];
let image = ImageRef::from_u8(64, 64, ColourFormat::Rgb, [
    (&plane, 64), (&plane, 64), (&plane, 64), (&[], 0),
])?;
let encoded = EncoderConfig::new().with_target_bits_per_pixel(4.0).encode(image)?;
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
    encoder.encode_into(image, &mut output)?;
    consume(&output.data);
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

Use `ImageRef::from_planar` to borrow a zenpixels `PlanarView` without copying.
The codec locates planes by role and uses each plane's sampling grid and
stride. `ImageRef::from_pixels` borrows packed RGB or three generic components
for the existing packed encoder path. `ImageRef::from_image` accepts an
`ImageView` with one primary signal and no auxiliary groups. These are native
APIs and work with `no_std + alloc`.

The typed input path requires one slab per plane, identity orientation and
uniform component packing. Start subsampled crops on the chroma grid.
Colorimetry, range and chroma siting travel out of band. The encoder preserves
sample codes at the input boundary, ignores unused bits in typed sample words
and leaves color conversion to the caller.

`ImageRef::from_u8` declares 8-bit samples. `from_u16` takes explicit precision
from 9 through 14 bits; u16 width alone does not imply source precision.
High-depth input is native-endian and LSB-aligned by default. An explicit
`with_msb_alignment(true)` on a raw slice image declares MSB alignment for
lossy encoding.

Strides count samples, including for packed three-channel input and u16 storage.
Each active plane must contain `(rows - 1) * stride + row_samples` elements;
padding after the last row is optional. Construction checks sizes and overflow
without reading pixels, allocating or converting them. RGB plane order is
R/G/B[/A]; subsampled YUV is Y/U/V[/A]. Unspecified component data stays
unspecified. This API does not infer colour metadata or convert colour spaces.

## Typed decoder output

`Decoder::decode_planar` allocates a `PlanarBuf` in the stream's native output
layout. `Decoder::decode_into_planar` writes into caller-owned `PlanarViewMut`
planes with matching formats and dimensions, preserving padding and attached
color information. `Decoder::plane_format` describes each plane's expected
role, sampling and packing. Unspecified 4:4:4 components use indexed generic
roles. Attach known color, signal range and chroma siting from the source
container.

For HDR, `EncoderConfig::encode_planar` returns the codestream and a
zenpixels `stream::FrameInfo` for the original sample interpretation.
Keep that description with the stream. Use `Decoder::decode_planar_with_context`
to restore the color space, matrix, range, chroma siting, diffuse white,
mastering display and content light metadata. Source color provenance in
`ColorOrigin` is carried separately. The decoder checks the external
component roles, sampling, precision and alpha declaration and chooses output
word packing from its own settings. For a proxy, pass the context of the coded
frame. Pass a decoded buffer's `as_view()` to `encode_planar` to carry that
interpretation into a re-encode, including YCbCr 4:4:4 with full-size alpha.
[RFC 9134, §3.3](https://www.rfc-editor.org/rfc/rfc9134.html#section-3.3)

Typed native input supports LSB- and MSB-aligned words for lossless and lossy
coding and ignores unused storage bits. The raw slice lossless input contract
requires LSB alignment.

Use `Decoder::component_bit_depth` to inspect each codestream declaration.
Typed output rejects mixed-depth streams because reference scaling uses the
first depth for every component. Packed V210 and packet row strips use the
raw-plane interfaces. The typed planar equivalent of V210 is three 10-bit
4:2:2 planes.

## Ordered packets

`encoder.packets(image)` returns the existing borrowed `PacketEncoder`.
Read `next_packet()` to release a header, then slices; holding a packet applies
backpressure. Dropping the operation returns retained scratch for reuse.
Input still consists of a complete borrowed image; packet output does not imply
incremental input rows. See [packet semantics](PACKET-API.md).

## Migrating the earlier unpublished API

| Earlier name/call | Current equivalent |
|---|---|
| `EncoderConfig { width, height, bit_depth, format, ... }` | `EncoderConfig::new()` for coding settings; `ImageRef` for input declaration/storage |
| `Encoder::new(fixed_config)?` | `settings.job().encoder()?`; lazy construction validates static policy |
| `encoder.encode(planes)` | `encoder.encode(image)` |
| `encoder.encode_into(planes, output)` | `encoder.encode_into(image, output)` |
| `encoder.packets(planes)` | `encoder.packets(image)` |
| Fixed-shape encoder and configuration | `EncoderSession` and `EncoderSessionConfig` retain the earlier explicit low-level behavior |

The session API remains available for integration/oracle code that deliberately
binds geometry during construction. The CLI continues using that route, with
unchanged flags and output contracts. Existing decoder entry points are unchanged.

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
`EncoderSessionConfig` retains the raw compatibility parameters and unchecked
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
qualification. Native `ImageRef` still borrows codec planes without introducing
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
