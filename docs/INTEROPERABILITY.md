# Weaknesses and independent interoperability

Assessment date: 2026-11-09. Product comparison is against the pinned
SVT-JPEG-XS 0.10.0. External crates are the published
[oxideav-jpegxs 0.0.9](https://crates.io/crates/oxideav-jpegxs/0.0.9) and
[ticoraw 0.2.0](https://crates.io/crates/ticoraw/0.2.0), with registry checksums
in the standalone [test workspace lockfile](../tools/interop-gate/Cargo.lock).
Repository descriptions and self-roundtrip claims are not interoperability
evidence. These tests compare actual encoded streams and native samples.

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
  are separate evidence. Windows/macOS execution and current full-platform
  performance qualification remain incomplete.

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
bytes or accepting more declarations.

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
[test tool README](../tools/interop-gate/README.md). Next work is the declaration
audit and small independent stream/transform checks for the pixel disagreements,
followed by a separate decision on Nikon extension support. No existing pixel
expectation was relaxed.
