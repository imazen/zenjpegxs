# Changelog

## [Unreleased]

- Update the development benchmark harness to zenbench 0.1.12. Historical benchmark receipts retain their original tool versions.

## [0.1.0] - 2026-12-09

### QUEUED BREAKING CHANGES

- Checked encoder settings are private, output budget has one typed policy, and `job().encoder()` returns `Result`. Explicit lossless/fixed-budget conflicts refuse; profile/level declarations are checked and unknown frame rate no longer claims a named rate level.

- Geometry-free `EncoderConfig` / `EncodeJob` / lazy `Encoder` take `ImageRef` at encode time. Previous fixed-shape types become `EncoderSessionConfig` / `EncoderSession`; migrate plane inputs to declared images or retain the explicit session route (4cd77ea7).

### Deferred optimizations

- Deep horizontal+vertical+scale/output inverse-wavelet fusion remains a future decoder-performance optimization. It is not a correctness or conformance gap: exact C-oracle encoder-byte/decoder-pixel gates pass without it. Completed output-side pieces in this release are native V210 scale+pack fusion and inverse-RCT linear-output fusion.

### Added

- Publish the package as `jpeg-xs` 0.1.0; Rust code imports it as `jpeg_xs`. The command-line binaries keep their `jpegxs-enc`/`jpegxs-dec` names.

- Native errors carry `whereat` location traces across the public frame/packet APIs; optional zencodec and media adapters preserve native detail in Pattern B `CodecError` envelopes.

- Resolve codec-ecosystem dependencies from published crates.io releases without git pins, patches, or exact development-version requirements.

- Automatic GitHub Actions CI: full C-oracle suite on Linux x86-64/ARM64 and macOS ARM64; C byte/pixel fixture replay on Windows x86-64/ARM64, i686 (multilib) and wasm32-wasip1; MSRV 1.89, package-size gate and coverage. `jpeg-xs` now packages with an exclude list instead of an include list.

- Optional zencodec image jobs and zencodec-media frame sessions, including
  mandatory interpretation boundaries, checked controls, bounded queues,
  native incremental reconstruction and shared testkit/C-decoder qualification
  (API review pending).
- Exact frame-byte targets, rational rate/clock types, explicit profile/level/transform selection, and an explicit native namespace. Unsupported future coding modes are not exposed as working setters.
- Wide V0 packet-length protection with an independent C-decoder lossless regression (b7c9217e).

- Explicit `with_target_bits_per_pixel(f64)` rate builder, `with_bpp(f64)` alias, and `with_target_bits_per_pixel_ratio(u32, u32)` for exact rates.

- Backport audited SVT-JPEG-XS correctness and performance work: lossless bandwidth validation, conformance/header normalization, batched separate-sign decoding, vectorized deadzone reconstruction fusion, incremental rate control, fused deadzone packing, sparse horizontal/vertical inverse-wavelet row skipping, native V210 input/output, and inverse-RCT linear-output fusion.

- Safe Rust `jpegxs-enc`/`jpegxs-dec` raw-file applications with SVT-style options, incremental packet output/strip decoding, CPU/worker controls, helpful diagnostics and C CLI process comparisons. Alternate-codec transcoding remains deferred.

- Native Windows x86-64/macOS ARM64 fixture execution at workers 1/4, bounded native Windows runtime tooling, and explicit platform qualification scope.

- Scaling row/tail controls through 8193 samples and page-ahead prefetch experiment receipts; retain original production loops and Rust 1.89 compatibility.

- Explicit FFmpeg Lcod payload-skip frontend variant with unchanged pinned controls, 22 interoperability cases and eight open-pipe frame checks.

- Bounded unary-run parity witnesses and an i270 counter comparison; retain the existing production reader after the candidate did not demonstrate a gain.

- Minimal integer wavelet axis-order witness, peer-only diagnostic, profile-signalling audit, and 45 exact unmodified-peer controls through explicit encoder declarations (ed2042f7, 4b3fcdd8).

- Standalone pinned oxideav-jpegxs/ticoraw interoperability assessment, public camera hash controls, and separately labelled declaration/encoder diagnostics (72e83fd6, 49e76499).

- Native container interoperability tool using zencodec-media, zenmp4 and zenwebm, plus JPEG XS MPEG-TS muxing (09ae212c).
- Private bounded frame worker ABI for framework interoperability controls (e49535c2).

- Strict registered-unit accounting with 12332 Rust mappings and 53 separately reported mandatory C infrastructure controls (e2018b33).
- Offline verification of all reference blobs and review locks for upstream test/build/workflow changes (e478228b).
- Test-only C ABI and external CMake overlay for original upstream kernel, decoder-corruption, binary-search and bitstream fixtures, with per-case Rust-call checks.
- Reusable encoded frame buffers through `Encoder::encode_into`, sharing the existing strided encoder and clearing output lengths on errors.
- Parity-gated isolated CPU/memory/heap profiling and optional Coz frame progress points, with attune/assembly attribution (caeab2c9).
- Representative real-image input preparation and persistent C/Rust frame benchmarks (fca15b25, 3b9f2756, 5bf4a902).

- Safe Rust JPEG XS encoder/decoder translation targeting SVT-JPEG-XS 0.10.0 (a06ed320).
- Scoped slice workers and persistent RCT/DWT state (b2766e2c, 1bb889fd, 31d30bea).
- C byte/pixel gates, native ARM and WASI execution, and AVX-512 emulation (e63aeaa1).
- Special-stream regressions for full/partial Sd tails at vertical levels 0/1/2 (71d0b4dd).

### Changed

- Pair media-tool zenpixels/zencodec main pins, qualify container publication and native macOS CLI controls, and document the native encoder factory/job gap.
- Add a standalone chart report for the audited i270 frame-call measurements.

- Use the published archmage/magetypes 0.9.31 releases, retaining Rust 1.89 support.

- Rename the unpublished public package to `jpegxs`, update Rust imports and local consumers, and add a strided encoder/output-reuse example.

- Align transform storage and pad decoder coefficient bands, preserving buffered/packet pixels and strict upstream coverage dispositions.

- Select padded 64-bit data stores after checking packet length plus eight spare bytes; preserve guarded tight-window and unary paths.

- Add runtime-dispatched 256-bit GFNI coefficient transposition with guarded writes and PDEP/portable tails.

- Inline coefficient-group serialization with local writer state; preserve guarded stores and record paired i270 counter evidence.

- Add bulk raw-GCLI row kernels with guarded nibble fallbacks and exact cursor/buffer controls; document the limited performance evidence.

- Accelerate uniform quantization/dequantization on AVX2 through archmage, preserving scalar-C rounding and malformed-input behavior; retain explicitly qualified frame measurements.

- Publish native MP4/Matroska frames immediately through explicit container boundaries and parser-minimum live reads, with open-pipe and independent C prefix controls.

- Batch encoder GCLI reductions through attune, with exhaustive scalar-C coefficient and vector-tail controls.

- Keep unary VLC decoding inline, with checked full-word refills and the existing zero-padded boundary behavior.
- Reuse a caller Rayon pool within the configured worker maximum; retain owned pools otherwise.

- Decode bitplanes with 32-group active masks and direct full-group stores, retaining partial/corrupt-stream semantics (7b577b28).
- Convert output pixels in sixteen-pixel i32 blocks with exact rounding bounds and retained wide/tail behavior (ad68c8b8).
- Specialize horizontal inverse wavelets by coefficient type, with checked row blocks and vector carry between blocks (bebb7e3c).

- Bound per-precinct encoder working storage and keep coefficient/prediction buffers contiguous (1ce43adf, ed5c8894).
- Cache exact rate-control line costs and use grouped bit-plane transposes, SIMD deadzone quantizers, and checked inverse-wavelet block loads (2f507b69, 74d4fc25, 0c53f09c, f4f3589e, 4059947b).
- Decode and inverse-quantize directly into disjoint frame coefficient rows (89a2227d).

### Fixed

- Compile the test-only C oracle with explicit signed wrapping so Apple Clang preserves the existing i32-extreme scaling assertion. Product arithmetic and assertions are unchanged.

- Return allocation errors for encoder weight/header/slice storage and private C-test session setup; retain the original OOMify assertions (31d5d422).
- Reconstruct short first slices using their actual precinct count in both decoder schedules; retain a real-stream C/Rust regression and explicit C oracle correction (f48023c5).

- Read four-bit values at every starting bit position, including byte crossings, matching the upstream bit-reader fixture (b19c5702).

- Initialize every retained worker scheduler and join worker teardown, preventing late TLS registration and incomplete session cleanup (55da5464).

- Reconstruct RCT slice row spans in the retained decoder pool while preserving delayed IDWT boundaries and independent component jobs (d1c0198d, 7fa115ad).

- Retain decoder frame/reconstruction arenas and consolidate entropy storage, eliminating measured one-core steady-state allocation while preserving changed-frame/error recovery (34c1b5d1).
- Compacted WGT indexing for missing 4:2:0 bands (da50b61d).
- Sd component-count validation and whole-frame output alignment (ebd00207).
- Oracle allocation geometry for subsampled Sd components (5951ea68).
- Correct final Sd precinct reconstruction in the explicitly patched C oracle and Rust, replacing the four formerly unstable oracle cases with strict default identity checks (71d0b4dd).
- Reconstruct every raw Sd row in serial, parallel and slice-overlap output, using an explicit second C oracle correction and 176-case special gate (10edbb5b).
- Cover per-precinct RCT alongside raw alpha, extending the strict special gate to 200/200 on x86 and native ARM (6fe05494).
