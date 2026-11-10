# jpegxs

JPEG XS encoding and decoding in safe Rust, built on
[SVT-JPEG-XS](https://github.com/OpenVisualCloud/SVT-JPEG-XS) 0.10.0.
The crate is unpublished. Its initial native frame/packet APIs have been reviewed;
the checked factory changes are under [API review](https://github.com/imazen/zenjpegxs/pull/4).

The codec accepts borrowed, strided pixel planes, reuses session storage, and
supports frame and ordered-packet calls. Slice-local packet decoding reconstructs
row strips before frame completion; whole-frame colour transforms finish on the
final packet. Encoding currently needs complete input frame planes.
The product crate uses `#![forbid(unsafe_code)]`, with runtime SIMD dispatch
through archmage/magetypes 0.9.31.

## Use

The package and Rust import are named `jpegxs`. Rust 1.89 or newer is required.
`std` is enabled by default; `--no-default-features` builds with `no_std + alloc`
and one worker. Check the library from this checkout with:

```sh
cargo check --manifest-path rust/Cargo.toml -p jpegxs
```

This example encodes three planar RGB channels with padded rows, then reuses
the output allocation for another frame. Strides count samples, including for
16-bit input:

```rust
use jpegxs::{ColourFormat, EncoderConfig, Error, ImageRef};

fn main() -> Result<(), Error> {
    let config = EncoderConfig::new()
        .with_target_bits_per_pixel(4.0)
        .with_color_transform(true)
        .with_threads(1);
    let stride = 72;
    let plane = vec![128u8; stride * 63 + 64];
    let image = ImageRef::from_u8(64, 64, ColourFormat::Rgb, [
        (&plane, stride), (&plane, stride), (&plane, stride), (&[], 0),
    ])?;
    // A one-shot encode creates its own job and binds geometry at this call.
    let first = config.clone().encode(image)?;
    // A retained executor reuses native state for matching video frames.
    let mut encoder = config.job().encoder()?;
    let mut output = encoder.encode(image)?;
    assert_eq!(output.data, first.data);
    encoder.encode_into(image, &mut output)?;
    assert_eq!(output.data, first.data);
    Ok(())
}
```

See the [complete example](rust/crates/zenjpegxs/examples/encode_rgb.rs),
[output reuse](docs/ENCODER-OUTPUT-REUSE.md) and [packet API](docs/PACKET-API.md).
`with_bpp(4.0)` is a short alias for `with_target_bits_per_pixel(4.0)`.
Reusable `EncoderConfig` settings have no dimensions or pixel format. A job
creates a lazy executor; each `ImageRef` supplies its own geometry and storage.
See the [API guide and migration](docs/ENCODER-API.md) for one-shot, retained and
packet encoding, and the scope of the zencodec design alignment. The
[revised API proposal](docs/ENCODER-API-DESIGN.md) separates output budgets,
fidelity, shared jobs and native/video sessions; the shared image/media integration is described in the
[shared API guide](docs/SHARED-CODEC-API.md). Remaining coding extensions stay
tracked separately.

The [command-line tools](rust/crates/jpegxs-cli/README.md), `jpegxs-enc` and
`jpegxs-dec`, accept SVT-style raw-frame/codestream arguments with helpful
diagnostics. Build with `cargo build --release --manifest-path rust/Cargo.toml -p jpegxs-cli`. Alternate-codec/container transcoding is deferred.
The [CLI assessment](docs/CLI-COMPATIBILITY.md) records compatibility limits.

## Verification

The test-only C oracle uses a [pinned source revision](PORTING.md) plus
[three explicit reconstruction corrections](reference/patches/README.md).
The product has no C codec dependency. Oracle-backed development tests and
examples also need CMake, Ninja, a C compiler, `ar` and `patch`.

- The original unit inventory accounts for 12,332 Rust mappings and 53 mandatory
  C infrastructure controls. The 2026-11-09 native x86 audit passes 4,924/4,924
  selected executions: 4,871 Rust-bound cases and 53 C controls, with zero skips.
  These are assertion-parity counts, not line coverage.
- Differential suites cover formats/depths, rate-control options, geometry,
  lossless coding, allocation failures and malformed streams. The expanded Sd
  special-stream gate passes 200/200 on x86 and native ARM.
- Native Windows x86-64 and macOS ARM64 each pass all 38 frozen C byte/pixel
  fixture sets with one and four Rust workers, plus a `no_std` library check.
  See the [platform validation](docs/PLATFORM-VALIDATION-2026-11-10.md) for exact scope.

The [upstream coverage record](docs/UPSTREAM-COVERAGE-PARITY.md) owns detailed
counts, golden/assertion synchronization, Valgrind results and remaining SDK
integration-fixture gaps. Windows ARM64 execution remains unmeasured.

## Performance and streaming

The [visual benchmark report](benchmarks/reports/i270_2026-11-09.html) presents
the audited numbers, qualification counts and historical-build limits.
The [i270 RGB8 comparison](benchmarks/i270_frame_calls_2026-11-09.md) checks all
468 configurations. On four P-cores, geometric-mean rates for the largest
prepared geometries are **604.1 MP/s encode / 790.1 MP/s decode**, versus
**357.5 / 621.8 MP/s** for corrected C 0.10. The means use 68/72 and 70/72 fully
quiet stages, respectively; single-core calls remain slower. These measurements
precede the stable SIMD dependency update. They are frame-call results, not
video-deadline or transport-latency measurements.

Earlier changing-video measurements cover native 1080p 8-bit YUV422 at 60 Hz:
Rust missed 3 of 3,600 paced deadlines and C missed zero. That cohort predates
the latest kernel changes. The [streaming assessment](docs/VIDEO-STREAMING.md)
records first-row timing and the remaining latency gap; the
[performance protocol](benchmarks/README.md) defines the other measurement scopes.

Separate [integration test tools](docs/FRAMEWORK-INTEGRATION.md) cover
FFmpeg, GStreamer, MTL and MP4/Matroska/MPEG-TS interoperability. Container muxers
are not part of the `jpegxs` library. Transport stalls and framework latency
remain unqualified.

The [interoperability audit](docs/INTEROPERABILITY.md) records tests against
oxideav-jpegxs 0.0.9 and ticoraw 0.2.0, including a profile-signalling defect in
49/133 of our/SVT default configurations. Explicit profile/level controls pass
45/45 with unmodified OxideAV at 8/10/12-bit fixed rate. Optional shared image jobs and bounded media sessions now implement the
[shared contracts](docs/SHARED-CODEC-API.md), including cancellation boundaries.
The [media design](docs/MEDIA-CONTROL-DESIGN.md) retains broader scheduling goals.

## Licence

Code is available under AGPL-3.0-only or an Imazen commercial licence.
Translated upstream code retains the
[BSD-2-Clause-Patent notice](LICENSE-UPSTREAM-BSD-2-Clause-Patent.md).
Public release requires a separate decision.

## Notice

You are solely responsible for determining if your use of jpeg-xs requires any additional licenses.
Imazen and Intel are not responsible for obtaining any such licenses, nor liable for any licensing fees due, in connection with your use of jpeg-xs.
