# Pixel and encoder contract review, 2026-11-10

The current native API is not a zencodec factory/job implementation. The product
has no zenpixels dependency and uses its own `PlanesRef`/`PlanesMut` views.
The separate media interoperability tool pins zenpixels and zencodec main together. The
[media/control document](MEDIA-CONTROL-DESIGN.md) is a proposal, not an adapter
that has already shipped.

## Dependency state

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

## Why geometry is currently in EncoderConfig

`Encoder::new` initializes a persistent fixed-shape SVT-style session. Width,
height, sampling, precision and decomposition determine headers, slice/precinct
layout, target bytes and retained transform/rate-control storage. That native
session needs a geometry binding before encoding. Its scratch can then be
reused across changed-content frames of the same configuration.

The name `EncoderConfig` currently combines reusable coding choices with that
session's input declaration. The reusable-settings layer should not require
width/height/format. The existing media proposal referenced zencodec, but this
native constructor did not implement its Config → Job → Executor split.

## Correct higher-level boundary

| Layer | Owns / binds |
|---|---|
| Reusable options | Rational rate, quantization, lossless, slice/decomposition policy, CPU/worker budget, compatible tool choices |
| Job and planning | Metadata/policy, Pulse, resource limits, actual destination access; an input declaration can be admitted here |
| Encode / begin-declared | Pixel geometry, descriptor, interpretation and sample precision supplied by the actual input |
| Retained native session | Validated fixed shape, headers, worker storage and reusable buffers, created after admission |

The zencodec source explicitly supports geometry in `EncodeDeclaration` and
pixel views. `EncodeJob::plan_encode` must not start workers, allocate native
image state, read pixels or publish output. Creating the executor may therefore
be lazy: bind its native session when `encode(pixels)` or `begin_declared`
receives the admitted declaration, not when cloning reusable options.

The intended image flow, **not implemented in jpeg-xs today**, is:

```text
options.clone().job()
    .with_pulse(control)
    .with_limits(limits)
    .encode(pixels_with_geometry_and_descriptor)
```

Planar video must use the canonical frame/plane interpretation and storage
contracts; a subsampled YUV frame cannot be flattened into an interleaved
`PixelSlice` with an invented RGB descriptor. Source precision and alignment
come from the sample encoding, not merely a u16 container. Unknown colour stays
unknown. Generic quality/effort mappings need actual support evidence; rational
BPP should remain directly available.

The retained video session may bind its fixed geometry once at preparation or
its first admitted frame. This preserves session/output reuse without making
geometry a reusable factory setting. A later incompatible frame must fail or
start an explicit new configuration epoch.

## Migration and honest capabilities

Keep the existing native session route while preparing the higher-level API
through review. An additive geometry-free options/factory avoids changing
reviewed struct literals immediately. Making `EncoderConfig` the eventual
geometry-free name and renaming its current session counterpart is a breaking
API decision; this review does not silently make that change.

Trait implementation requires the paired pixel/ICC cohort to compile, truthful
metadata/fidelity/format capabilities, limits before native admission, retained
Pulse handling and controlled terminal behavior. A wrapper that accepts settings
but ignores those contracts is not a conforming adapter.

Current encoding borrows a complete frame. Generic planning must report that
whole-raster requirement; it cannot claim incremental row input. Native ordered
packet output and decoded strips are separate capabilities. The generic
whole-raster plan cannot be labelled row-streaming just because the native
packet encoder exposes slices during computation. Preserve exact C bytes and
pixels, row strides, errors and reusable storage through any API migration.

The next implementation should use the existing zencodec traits and canonical
pixel/frame types with the paired cohort, then run its conformance
testkit plus the JPEG XS C parity gates. This review adds no parallel public job
protocol and claims no completed adapter.
