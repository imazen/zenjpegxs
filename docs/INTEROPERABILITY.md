# Weaknesses and independent interoperability

Assessment date: 2026-11-09. Product comparison is against the pinned
SVT-JPEG-XS 0.10.0. External crates are the published
[oxideav-jpegxs 0.0.9](https://crates.io/crates/oxideav-jpegxs/0.0.9) and
[ticoraw 0.2.0](https://crates.io/crates/ticoraw/0.2.0), with registry checksums
in the standalone [test workspace lockfile](../tools/interop-gate/Cargo.lock).
Repository descriptions and self-roundtrip claims are not interoperability
evidence. These tests compare actual encoded streams and native samples.

The later [axis-order triage](#axis-order-triage) resolves the measured pixel
disagreements and identifies a separate profile-signalling defect in our/SVT
defaults. Earlier results below remain the unmodified-crate baseline.

## Weaknesses relative to SVT

- The measured four-core changing-video pipeline remains slower: Rust median
  frame completion is 8.756–8.846 ms across three launches, versus
  6.128–6.424 ms for C. The separate paced arms replay 60 public 1080p YUV422
  frames at 60 Hz, 1,200 rounds per launch. Rust misses 3/3,600 deadlines;
  C misses 0/3,600. This measures complete-plane input to final decoded rows,
  not camera capture, network or display latency. The
  [sustained video receipt](../benchmarks/streaming_sequence_2026-11-09.json)
  retains all nine burst/paced runs and source/input identities.
- The typed Rust frame/packet APIs do not replace every C SDK queue, callback,
  ABI or application contract. The private framework bridge accepts frame-mode
  clients; native Rust packet calls are a separate path.
- Framework qualification covers one FFmpeg version, GStreamer progressive and
  both field orders, and MTL progressive kernel-socket loopback. Hardware DPDK,
  transport stalls/jitter/loss, MTL interlaced/lossless modes and frontend latency
  remain unqualified. See [framework scope](FRAMEWORK-INTEGRATION.md).
- Missing exact SDK sample assets leave original external integration scripts
  incomplete. The registered unit ledger and generated integration controls
  are separate evidence. Native Windows x86-64/macOS ARM64 fixture execution now
  passes at workers 1/4 ([platform scope](PLATFORM-VALIDATION-2026-11-10.md));
  current full-platform performance qualification remains incomplete.

Resource receipt for the sustained video cohort (including preloaded fixture
and golden storage, rather than isolated codec working memory):

```text
run-heavy: done rc=0 199s | peak-RSS 0.56GiB | min-avail 48147MiB | peak-load 2.95
```

## Broader format and application limits

- Encoder input is complete borrowed frame planes. Row-fed capture encoding is
  absent. Packet output alone does not remove upstream frame buffering.
- Grayscale, 15/16-bit, forward Star-Tetrix, encoder NLT selection and general
  component-set encoding are absent from our public encoder. Decoder planes
  are capped at four and supported arrangements; even two-component streams
  need a layout/API extension. These are shared limits or extensions beyond
  the pinned SVT encoder, not demonstrated Rust regressions.
- Star-Tetrix and some RCT fallback decoding retain frame-wide coefficients
  and release rows at frame completion. Lossless/unspecified-Lcod packet decode
  is rejected, although the framer can split those streams. See [packet modes](PACKET-API.md).
- There is no unified caller-selected memory/work budget or cancellation token
  for running codec operations. Stream limits, thread budgets and allocation
  failure tests do not establish a complete service resource policy.
- Native MPEG-TS demux, audio synchronization and a standalone boxed JXS
  still-image frontend are absent/unqualified. MP4/Matroska and TS integration
  results have their own explicitly limited scopes.
- Nikon HE/HE* needs vendor parsing, geometry/progression handling and transfer
  reconstruction. Standard Star-Tetrix support does not supply those pieces.

## Published-crate interoperability results

The [published-crate receipt](../benchmarks/interop_published_2026-11-09.json)
retains source/binary/input identities and results. The matrix has 349 explicit
cells: 346 streams and three expected encoder configuration rejections
(14-bit lossless RGB-RCT, V0/V1/V2). Inputs have textured/noise samples;
comparisons preserve native component order and high-bit-depth precision.

| Direction/control | Measured result |
| --- | --- |
| Our encoder versus SVT encoder | 133/133 emitted streams byte-identical |
| Our decoder versus SVT, those streams | 133/133 exact, including Rust 1/4 workers and strided padding |
| Our/SVT streams → published OxideAV decoder | 0/133 accepted; declaration validation rejects every stream |
| Published OxideAV streams → our/SVT decoder | 0/213 accepted by either decoder |
| Ordinary generated streams → ticoraw | 0/346 accepted; its camera-specific PIH extension is absent |
| Public Nikon HE/HE* samples → ticoraw | 13/13 match upstream frozen CFA SHA-256; full NEF and extracted-strip pixels agree |
| Those 13 camera strips → our/SVT/OxideAV decoders | 0/13 accepted by each |

The camera controls span the public manifest's seven bodies and HE/HE* modes,
including its DX, square and widescreen geometries. Downloads verify their
published CC0 source-file hashes. The frozen output expectations are from the
[ticoraw conformance manifest](https://github.com/lukaj99/ticoraw/blob/9b39dacd5efe88850bf0d43d21b09f01c0e4ce7f/conformance/manifest.toml).
No third-party encode output is used as a shipped artifact or training input.

Resource receipt for the complete published-crate assessment, including the
13 camera controls and source/artifact hashing:

```text
run-heavy: done rc=0 38s | peak-RSS 0.46GiB | min-avail 48085MiB | peak-load 1.88
```

This is harness RSS, including fixtures and independent decoders, not product
streaming working memory. No peer speed comparison was run.

## Isolating the disagreements

Our default declarations match SVT. OxideAV's validation rejects level values
such as 0x040c and profiles such as 0x6ec0/0x3240. It also rejects a 14-bit stream
declared Main444.12. This exposes a declaration compatibility/audit requirement;
counting SVT byte parity alone cannot resolve it. The scope and code assignments
need checking against the intended standard edition before changing emitted
bytes or accepting more declarations. The partial profile audit below already
establishes invalid declarations in 49 of these streams.

Separate copies clearing only Ppih/Plev let OxideAV decode all 133 payloads:
87 match exactly and 46 disagree. All 46 disagreements are in lossless cases;
our/SVT pixels retain exact source identity. All 68 fixed-rate payloads and
19 lossless payloads match. Our own decoded pixels remain unchanged for every
declaration-only copy. These are diagnostic results, not successful decoding
of the original declared streams.

In the other direction, the published peer encoder writes Br=8. Our/SVT parser
requires Br=4. A private Br=4-only encoder diagnostic still has 207/207 emitted
streams rejected, exposing an additional issue: first-precinct mode selection
can signal vertical prediction when our/SVT decoder has no predecessor.
The private patch then excludes vertical-prediction candidates as well.
Of its 207 emitted streams, our/SVT accept 204 and agree exactly with each
other on all 204; 108 match the peer decoder and 96 disagree. The remaining
three are two/five/eight-component scope probes. Six peer configurations cannot
encode under the patched Br=4 constraint. The
[diagnostic receipt](../benchmarks/interop_diagnostic_2026-11-09.json) records
the private changes separately. This narrows the investigation; it neither
qualifies the published encoder nor settles every disagreement against the
wire specification.

Reproduction, strict controls and retained-artifact policy are in the
[test tool README](../tools/interop-gate/README.md). No existing pixel expectation
was relaxed.

## Axis-order triage

OxideAV 0.0.9's joint 2D forward transform applies horizontal then vertical;
its inverse applies vertical then horizontal. The official edition-3 software
applies the forward joint level in vertical-then-horizontal order, with inverse
passes in reverse order (see the [source and review evidence](UPSTREAM-PATCH-PREPARATION.md)).
The full normative Annex E text was not independently available for this review. Integer 5/3 lifting rounds between passes, so these operations
do not commute. Matched self-roundtrips do not expose that order difference.

The [minimal executable witness](../tools/interop-gate/src/bin/axis_order.rs)
uses the two-sample lifting equations directly. For a 2×2 input with rows
`[0,0]` and `[1,0]`, the required LL/HL/LH/HH coefficients are `[1,-1,1,-1]`.
The published peer forward transform gives `[1,0,1,-1]`. Its inverse decodes
the required coefficients as `[0,-1,2,0]` rather than `[0,0,1,0]`, while its
self-roundtrip passes. This is a transform-order defect in the published peer,
not evidence that our decoder should change its rounding.

A private axis-order swap uses the existing peer's 1D kernels through
transposition, alongside the already explicit Br=4/no-prediction changes.
Results in the [triage receipt](../benchmarks/interop_axis_triage_2026-11-09.json):

- All 133 declaration-neutral copies of our/SVT streams now match the peer
  decoder exactly, resolving all 46 earlier lossless disagreements.
- All 204 accepted diagnostic peer streams now match our/SVT pixels exactly,
  resolving all 96 earlier disagreements. This includes the tested Star-Tetrix,
  suppressed-component, grayscale and odd-size probes.
- Two/five/eight-component streams remain unsupported by our/SVT layout path;
  six peer cases remain unencodable under the diagnostic Br=4 constraint.

Product pixels and existing assertions are unchanged. This qualifies the stated
root cause for this measured matrix, not every peer codec feature. Br=8 remains
outside the Br=4/5 field values; our/SVT currently support only Br=4. The separate
first-precinct prediction rejection needs its own syntax/semantic review,
especially when raw fallback makes prediction unused; do not relax the existing
malformed-input contract on the strength of this diagnostic alone.

```text
axis diagnostic matrix: run-heavy: done rc=0 14s | peak-RSS 0.29GiB | min-avail 48675MiB | peak-load 0.70
published minimal witness: run-heavy: done rc=0 7s | peak-RSS 0.14GiB | min-avail 48649MiB | peak-load 0.47
```

## Profile-signalling audit

There are two separate issues. The peer's Part-2 table covers the older profile/
level set, so some newer declarations are unsupported there. Our/SVT defaults
also declare profiles that their actual configurations exceed: 14-bit precision
under a 10/12-bit profile, or V2 under a Main profile limited to V1.

The independent [two-constraint audit](../tools/audit-signalling.py) reads the
actual headers and checks profile precision and vertical decomposition directly.
It finds [49/133 affected defaults](../benchmarks/signalling_audit_2026-11-09.json):
31 precision violations and 24 vertical-level violations, with overlap. Passing
these two checks does not establish complete profile or buffer-model compliance.
This is a product signalling defect even though bytes match SVT.

A strict profile policy should choose an actually supported conformance point,
require explicit unrestricted signalling, or reject an incompatible request
before publishing headers. Our current zero profile override means automatic
selection, so it cannot explicitly request unrestricted. Fixing defaults changes
the byte-parity contract and requires a deliberate compatibility decision;
an additive validated media configuration is the initial proposal. See the
[media/control design and encoder priorities](MEDIA-CONTROL-DESIGN.md).

## Explicit profile/level controls with the published peer

The existing `profile_override` and `level_override` fields already permit a
positive interoperability control without rewriting output or patching a peer.
The [separate receipt](../benchmarks/interop_declared_profiles_2026-11-09.json)
passes 45/45 original emitted streams through unmodified oxideav-jpegxs 0.0.9,
our decoder and SVT, with exact native pixels and C/Rust encoder bytes.

These are regular 8bpp streams at 128×48, with 8/10/12-bit precision,
V0/V1/V2, and 4:4:4/4:2:2/RGB-RCT/four-component/4:2:2-alpha layouts.
Main profiles cover V0/V1 and corresponding High profiles cover V2; 2k-1 and
9bpp give compatible upper bounds for this geometry/rate. This is a separate
configured cohort, not a replacement for the 0/133 automatic-declaration result.
It covers neither lossless nor 14-bit nor 4:2:0 peer interoperability, and does
not establish complete buffer-model conformance.

The same run rechecks the unchanged 349-cell baseline: its case-result digest
remains identical to the earlier published-crate run. Resource receipt:

```text
run-heavy: done rc=0 7s | peak-RSS 0.03GiB | min-avail 48542MiB | peak-load 0.42
```
