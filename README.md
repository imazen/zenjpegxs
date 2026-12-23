# <img src="https://raw.githubusercontent.com/imazen/zenjpegxs/main/assets/icon.svg" width="32" height="32" align="absmiddle" alt=""> jpeg-xs

<!-- crates.io:skip-start -->
[![CI](https://img.shields.io/github/actions/workflow/status/imazen/zenjpegxs/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/imazen/zenjpegxs/actions/workflows/ci.yml)
<!-- crates.io:skip-end -->
[![crates.io](https://img.shields.io/crates/v/jpeg-xs.svg?style=flat-square)](https://crates.io/crates/jpeg-xs)
[![docs.rs](https://img.shields.io/docsrs/jpeg-xs?style=flat-square)](https://docs.rs/jpeg-xs)
[![MSRV 1.89](https://img.shields.io/badge/MSRV-1.89-blue.svg?style=flat-square)](https://github.com/imazen/zenjpegxs)

<a href="#license--support">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://www.imazen.io/badges/zenjpegxs-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="https://www.imazen.io/badges/zenjpegxs-light.svg">
    <img alt="Imazen Support zenjpegxs spec plate" src="https://www.imazen.io/badges/zenjpegxs.svg">
  </picture>
</a>

jpeg-xs encodes and decodes JPEG XS video in safe, portable Rust. It is designed for low-latency production workflows, offers frame and packet APIs, and reuses memory efficiently across repeated images.

The codec accepts borrowed, strided pixel planes, reuses session storage, and
supports frame and ordered-packet calls. Slice-local packet decoding reconstructs
row strips before frame completion; whole-frame colour transforms finish on the
final packet. Encoding currently needs complete input frame planes.
The product crate uses `#![forbid(unsafe_code)]`, with runtime SIMD dispatch
through archmage/magetypes 0.9.33.

## Use

The package is named `jpeg-xs`; Rust code imports it as `jpeg_xs`. Rust 1.89 or newer is required.

```toml
[dependencies]
jpeg-xs = "0.1"
```

`std` is enabled by default; `--no-default-features` builds with `no_std + alloc`
and one worker.

Native frame APIs support zenpixels independently of the optional `zencodec`
feature. Borrow a `PlanarView`, `PixelView` or single-signal `ImageView` with
`ImageRef`, and decode to a `PlanarBuf` or into existing mutable planes.

This example encodes three planar RGB channels with padded rows, then reuses
the output allocation for another frame. Strides count samples, including for
16-bit input:

```rust
use jpeg_xs::{ColourFormat, EncoderConfig, ImageRef};

fn main() -> jpeg_xs::Result<()> {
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
diagnostics. Build with `cargo build --release --manifest-path rust/Cargo.toml -p jpeg-xs-cli`. Alternate-codec/container transcoding is deferred.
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
are not part of the `jpeg-xs` library. Transport stalls and framework latency
remain unqualified.

The [interoperability audit](docs/INTEROPERABILITY.md) records tests against
oxideav-jpegxs 0.0.9 and ticoraw 0.2.0, including a profile-signalling defect in
49/133 of our/SVT default configurations. Explicit profile/level controls pass
45/45 with unmodified OxideAV at 8/10/12-bit fixed rate. Optional shared image jobs and bounded media sessions now implement the
[shared contracts](docs/SHARED-CODEC-API.md), including cancellation boundaries.
The [media design](docs/MEDIA-CONTROL-DESIGN.md) retains broader scheduling goals.

## License & Support

**Imazen Support:** Tier 3 — Best-Effort / Niche · **Semver API:** Research

Sustainably maintained by [Imazen](https://www.imazen.io). Our business, for the last 15 years, has been entirely focused on providing reliable OSS libraries, tools, and imaging servers to developers. Your support, through commercial licenses and support plans, enables this.

Translated upstream code retains the [BSD-2-Clause-Patent notice](https://github.com/imazen/zenjpegxs/blob/main/LICENSE-UPSTREAM-BSD-2-Clause-Patent.md), copyright Intel Corporation. This repository and its commercial support are provided by Imazen; Intel's upstream license terms continue to apply to the translated upstream code.

Dual-licensed under a [commercial permissive license](https://github.com/imazen/zenjpegxs/blob/main/LICENSE-COMMERCIAL) or [AGPL-3.0](https://github.com/imazen/zenjpegxs/blob/main/LICENSE-AGPL3):

- **Commercial permissive — All Products Pack ($1+):** For as little as $1 (startup/OSS tiers, sliding scale by org size, 40% off for charities), buy a permissive-style (Apache-ish) license to use **ALL** of our products — every `zen*` crate, [Imageflow](https://github.com/imazen/imageflow), and [ImageResizer](https://github.com/imazen/resizer) — in closed-source and SaaS projects with no source-sharing requirement. [Pricing & 60-day free trial →](https://www.imazen.io/pricing)
- **AGPL-3.0:** Free for open use; requires sharing source if you distribute or serve over a network/SaaS.

## Part of the Imazen Ecosystem

| | |
|:--|:--|
| **Codecs** ¹ | [zenjpeg] · [zenpng] · [zenwebp] · [zengif] · [zenavif] · [zenjxl] · [zenjxl-decoder] · [jxl-encoder] · [zenbitmaps] · [zentiff] · [ultrahdr] · **zenjpegxs** |
| Internals & compression | [rav1d-safe] · [zenavif-parse] · [zenavif-serialize] · [zenav1-svt] · [zenflate] · [zenzstd] · [zenhash] |
| Processing & color | [zenresize] · [zenquant] · [zenblend] · [zenfilters] · [zensally] · [zentone] · [zenpixels] · [zenpixels-convert] · [linear-srgb] · [garb] · [zenyuv] · [lcms] |
| Pipeline, metrics & ML | [zenpipe] · [zencodec] · [zencodecs] · [zenlayout] · [zennode] · [zenwasm] · [zensim] · [zensim-regress] · [fast-ssim2] · [butteraugli] · [zenanalyze] · [zenpredict] · [zenpicker] · [zenanalyze-api] · [imazen-26] |
| Rust foundations | [archmage] · [magetypes] · [magemath] · [enough] · [how-far] · [how-far-really] · [whereat] · [zenbench] · [winarm-cpufeatures] · [cargo-copter] · [cargo-read] |
| Products & catalog | [Imageflow] ([.NET][imageflow-dotnet] · [Node][imageflow-node] · [Go][imageflow-go]) · [Imageflow Server] · [ImageResizer] (C#) · [All 80+ crates & support tiers](https://www.imazen.io/open-source) · [All Products Pack](https://www.imazen.io/pricing) |

<sub>¹ 100% safe, pure-Rust codecs</sub>

[Imazen Open Source](https://www.imazen.io/open-source) · [All Products Pack ($1+)](https://www.imazen.io/pricing) · [@imazen](https://github.com/imazen) · [@lilith](https://github.com/lilith) · [lib.rs/~lilith](https://lib.rs/~lilith)

[zenjpeg]: https://github.com/imazen/zenjpeg
[zenpng]: https://github.com/imazen/zenpng
[zenwebp]: https://github.com/imazen/zenwebp
[zengif]: https://github.com/imazen/zengif
[zenavif]: https://github.com/imazen/zenavif
[zenjxl]: https://github.com/imazen/zenjxl
[zenjxl-decoder]: https://github.com/imazen/zenjxl-decoder
[jxl-encoder]: https://github.com/imazen/jxl-encoder
[zenbitmaps]: https://github.com/imazen/zenbitmaps
[zentiff]: https://github.com/imazen/zenextras
[ultrahdr]: https://github.com/imazen/ultrahdr
[rav1d-safe]: https://github.com/imazen/rav1d-safe
[zenavif-parse]: https://github.com/imazen/zenavif
[zenavif-serialize]: https://github.com/imazen/zenavif
[zenav1-svt]: https://github.com/imazen/zenav1-svt
[zenflate]: https://github.com/imazen/zenflate
[zenzstd]: https://github.com/imazen/zenzstd
[zenhash]: https://github.com/imazen/zenhash
[zenresize]: https://github.com/imazen/zenresize
[zenquant]: https://github.com/imazen/zenquant
[zenblend]: https://github.com/imazen/zenblend
[zenfilters]: https://github.com/imazen/zenpipe
[zensally]: https://github.com/imazen/zensally
[zentone]: https://github.com/imazen/zentone
[zenpixels]: https://github.com/imazen/zenpixels
[zenpixels-convert]: https://github.com/imazen/zenpixels
[linear-srgb]: https://github.com/imazen/linear-srgb
[garb]: https://github.com/imazen/garb
[zenyuv]: https://github.com/imazen/zenjpeg
[lcms]: https://github.com/imazen/lcms
[zenpipe]: https://github.com/imazen/zenpipe
[zencodec]: https://github.com/imazen/zencodec
[zencodecs]: https://github.com/imazen/zenpipe
[zenlayout]: https://github.com/imazen/zenpipe
[zennode]: https://github.com/imazen/zennode
[zenwasm]: https://github.com/imazen/zenwasm
[zensim]: https://github.com/imazen/zensim
[zensim-regress]: https://github.com/imazen/zensim
[fast-ssim2]: https://github.com/imazen/fast-ssim2
[butteraugli]: https://github.com/imazen/butteraugli
[zenanalyze]: https://github.com/imazen/zenanalyze
[zenpredict]: https://github.com/imazen/zenanalyze
[zenpicker]: https://github.com/imazen/zenanalyze
[zenanalyze-api]: https://github.com/imazen/zenanalyze
[imazen-26]: https://github.com/imazen/imazen-26
[archmage]: https://github.com/imazen/archmage
[magetypes]: https://github.com/imazen/archmage
[magemath]: https://github.com/imazen/archmage
[enough]: https://github.com/imazen/enough
[how-far]: https://github.com/imazen/how-far
[how-far-really]: https://github.com/imazen/how-far
[whereat]: https://github.com/lilith/whereat
[zenbench]: https://github.com/imazen/zenbench
[winarm-cpufeatures]: https://github.com/imazen/winarm-cpufeatures
[cargo-copter]: https://github.com/imazen/cargo-copter
[cargo-read]: https://github.com/imazen/cargo-read
[Imageflow]: https://github.com/imazen/imageflow
[Imageflow Server]: https://github.com/imazen/imageflow-dotnet-server
[ImageResizer]: https://github.com/imazen/resizer
[imageflow-dotnet]: https://github.com/imazen/imageflow-dotnet
[imageflow-node]: https://github.com/imazen/imageflow-node
[imageflow-go]: https://github.com/imazen/imageflow-go

## Notice

You are solely responsible for determining if your use of jpeg-xs requires any additional licenses.
Imazen and Intel are not responsible for obtaining any such licenses, nor liable for any licensing fees due, in connection with your use of jpeg-xs.
