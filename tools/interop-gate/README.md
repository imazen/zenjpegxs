# Independent codec assessment

Unpublished test tooling for zenjpegxs, SVT-JPEG-XS 0.10.0,
[oxideav-jpegxs 0.0.9](https://crates.io/crates/oxideav-jpegxs/0.0.9) and
[ticoraw 0.2.0](https://crates.io/crates/ticoraw/0.2.0). The external crates are
dependencies of this separate workspace only. Product dependencies are unchanged.

Run from the repository root on an eligible idle host:

```sh
just interop-build /absolute/new-build.log
just interop-camera-fetch /absolute/new-camera-directory all
just interop rust/target/release/zenjpegxs-interop-gate /absolute/new-run /absolute/new-camera-directory
just interop-summary /absolute/new-run /absolute/new-run.log /absolute/new-receipt.json
```

Every output directory must be fresh. The camera fetch uses the manifest at the
published ticoraw package's source revision, verifies file size and SHA-256,
and retains the original manifest and links. Camera directories enter through
`codec-corpus::Corpus::local_path`. Missing files fail; omitting the camera
argument explicitly selects the generated matrix alone.

The 349-cell matrix uses deterministic textured/noise planes, 128×48 geometry,
4:4:4/4:2:2/4:2:0/RGB-RCT/four-component/4:2:2-alpha layouts, 8/10/12/14-bit
samples, V0/V1/V2 and multiple slices. Our encoder has fixed 8bpp and lossless
controls; the peer has integer lossless, integer lossy and high-precision lossy
controls. Scope probes add grayscale, 16-bit, two/five/eight components,
Star-Tetrix, suppressed components and odd dimensions. This is an enumerated
compatibility study, not a rate/quality or performance comparison.

Raw native components are compared in codestream order, without RGB conversion.
Rust input/output have seven samples of row padding; output padding is checked.
One/four-worker Rust output must agree with SVT where accepted. Every accepted
stream, decoded plane, error, first differing byte, binary hash and source
snapshot is retained. Lossless encoder self-controls compare against the actual
source samples. The runner fails missing cells, panics, failed controls or
camera hash disagreements. Its successful exit means the assessment completed;
cross-codec rejections and pixel disagreements remain explicit findings.

Separate declaration-only diagnostic copies clear Ppih/Plev without changing
payloads. They never count as original-stream interoperability. A second
optional diagnostic copies the published peer source, changes its encoder Br
from 8 to 4, and optionally excludes vertical-prediction candidates. Its builder
verifies the original source digest, preserves the published binary, retains
the exact patch and builds a separately labelled binary. Results from this
private patch do not describe the published crate.

`--swap-axis-order` separately transposes around the peer's existing 2D kernels
to exchange its forward/inverse pass order. The published-crate `axis_order`
executable supplies a minimal integer-lifting counterexample; run it only with
the unmodified registry dependency. These diagnostics are correctness tests,
not performance comparisons.

```sh
just interop-diagnostic-build /absolute/published-peer-source /absolute/new-diagnostic-build /absolute/published-control rust/target --no-prediction
just interop /absolute/new-diagnostic-build/br4-diagnostic /absolute/new-diagnostic-run '' private-br4-nopred-diagnostic
just interop-diagnostic-build /absolute/published-peer-source /absolute/new-axis-build /absolute/published-control rust/target --no-prediction --swap-axis-order
just interop-axis-control rust/target/release/axis_order /absolute/new-axis-control.log
just interop-signalling-audit /absolute/published-run /absolute/new-signalling-audit.json
just interop /absolute/published-binary /absolute/new-declared-run '' published-declaration-controls true
```

See [results and weaknesses](../../docs/INTEROPERABILITY.md).
