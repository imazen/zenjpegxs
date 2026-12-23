# Pixel and encoder contract review, 2026-11-10

The native API now separates geometry-free `EncoderConfig`, owned `EncodeJob`,
a checked lazy retained `Encoder`, and validated borrowed `ImageView` input. Dimensions,
sampling, precision, alignment and strides bind at encode time. The earlier
fixed-shape route is explicitly named `raw::EncoderSession` / `raw::EncoderSessionConfig`.
See the [API guide and migration](ENCODER-API.md).

This resolves the native constructor naming and input-binding issue identified
in the initial review. The subsequent optional
[shared adapter](SHARED-CODEC-API.md) implements generic image traits and canonical
video planes, with their own qualification. The default native path retains its
no_std borrowed planes without pixel/conversion dependencies.

## Dependency state

Earlier native/media-gate snapshot (the standalone media tool retains these
pins). The optional product adapter now follows zencodec main `1fb997bb` and its
paired zenpixels `fde59b96`; see the shared integration inventory.

Observed committed revisions:

| Component | Revision / state |
|---|---|
| zenpixels main | `3286169c7ef5b1e66ac841c3d8204eb54e390f8c`, version 0.3.1 |
| JPEG XS media-gate pixel pin | `3286169c7ef5b1e66ac841c3d8204eb54e390f8c`, matching inspected main |
| JPEG XS media-gate zencodec pin | `1fb997bb88e7405e6a315bf1f0b22f71e99be272`, matching inspected main |
| zencodec main inspected | `1fb997bb88e7405e6a315bf1f0b22f71e99be272` |
| zencodec main's own pixel patch | `fde59b96632557592cffa9b7301acd8db96ed078`, 263 commits behind that pixel main revision |

The moving main revision can be resolved with
`gh api repos/imazen/zenpixels/branches/main --jq .commit.sha`.
The comparisons above are dated observations between immutable commits, not
ongoing promises about branch heads.

The previous pixel pin (`fa836abf72afe9826e866dc25712b7c800323962`)
was 345 commits behind inspected main. Updating pixels alone with the previous
zencodec snapshot (`1816b4d0`) fails with ten missing/private ICC helper errors.
Updating both dependencies together compiles without source changes to the
media tool or its dependencies. The source preparation script and lockfile now
pin that pair. The original dated qualification receipts retain their original
cohort; the [refresh receipt](../benchmarks/contracts_2026-11-10.json) records
five unit controls, all 22 container cases and all eight open-pipe assertions.
Clippy passes with warnings denied.

The historical `tools/bench-inputs` preparer remains on its frozen published
zencodec 0.1.26 / zenpixels-convert 0.2.16 cohort. Replacing that cohort would
require verifying generated input bytes before reusing any timing receipt.
It is not synchronized with pixel main, and is not part of the native codec
or the media-gate dependency graph.

Sources: [pixel main](https://github.com/imazen/zenpixels/commit/3286169c7ef5b1e66ac841c3d8204eb54e390f8c),
[zencodec manifest](https://github.com/imazen/zencodec/blob/1fb997bb88e7405e6a315bf1f0b22f71e99be272/Cargo.toml),
[design rationale](https://github.com/imazen/zencodec/blob/1fb997bb88e7405e6a315bf1f0b22f71e99be272/docs/DESIGN.md),
[factory/job traits](https://github.com/imazen/zencodec/blob/1fb997bb88e7405e6a315bf1f0b22f71e99be272/src/traits/encoding.rs),
[encoder/input binding](https://github.com/imazen/zencodec/blob/1fb997bb88e7405e6a315bf1f0b22f71e99be272/src/traits/encoder.rs),
and [encode declaration/planning](https://github.com/imazen/zencodec/blob/1fb997bb88e7405e6a315bf1f0b22f71e99be272/src/encode_plan.rs).

## Ownership and truthful capabilities

| Layer | Owns / binds |
|---|---|
| `EncoderConfig` | Geometry-free coding settings and worker budget |
| `EncodeJob` | Owned settings for an independent operation |
| `Encoder` | Lazy executor; retains the admitted native session |
| `ImageView` at encode/packets | Geometry, sampling, source precision/alignment and borrowed strided storage |
| `raw::EncoderSession` | Explicit fixed-shape native headers, rate budgets and reusable worker storage |

Creating settings, jobs or lazy executors starts no workers and allocates no
image storage. Matching frames reuse the native session; changed image
declarations are admitted through a replacement session before replacing the
previous one. Errors clear reusable output lengths. Failed admission preserves
the previous session.

The shared trait adapter must retain metadata/policy requirements, resource limits and Pulse,
with limits before native admission and controlled terminal behavior. It must
use canonical planar interpretation/sample contracts, not flatten subsampled
YUV into an invented RGB `PixelSlice`. Generic planning must truthfully report
whole-raster input. Native ordered packet output does not imply incremental row
input or generic row-streaming capability.

The [media/control proposal](MEDIA-CONTROL-DESIGN.md) owns queue, cancellation
and adapter plans. Their conformance testkit and JPEG XS C parity gates remain
required before those capabilities can be claimed. No metadata or cancellation
setter was added that would silently ignore its argument.
