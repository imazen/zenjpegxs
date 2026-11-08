# Video streaming and latency

As of 2026-11-08, the codec supports repeated synchronous frame calls with
retained workers, scratch storage and caller-owned strided planes. It does not
yet expose compressed slices or decoded rows before a complete frame call
finishes. The private upstream packet adapter collects a complete compressed
frame before calling Rust. Passing its packet assertions establishes transport
compatibility, not incremental decoding latency.

## Measured frame processing

The [468-cell timing run](../benchmarks/current_vs_c_2026-11-07.md) contains one
1920×1080 RGB8 screen image: input 8201 in the
[frozen selection](../benchmarks/representative-selection.tsv). The table below
extracts its four-core cases. Each value is the mean of 30 interleaved zenbench
timing rounds, in milliseconds per complete frame call. Encoding and decoding
are measured separately, with warm persistent sessions and reused output.

| Preset | bpp | Rust encode ms | C encode ms | Rust decode ms | C decode ms |
|---|---:|---:|---:|---:|---:|
| LowLatency + RGB RCT | 2 | 7.306 | 6.432 | 5.515 | 4.077 |
| LowLatency + RGB RCT | 4 | 6.441 | 6.181 | 5.386 | 4.208 |
| LowLatency + RGB RCT | 8 | 7.574 | 7.021 | 5.355 | 5.008 |
| LowCpu, independent RGB | 2 | 6.806 | 9.407 | 4.308 | 3.724 |
| LowCpu, independent RGB | 4 | 7.397 | 10.608 | 4.661 | 4.229 |
| LowCpu, independent RGB | 8 | 8.750 | 12.333 | 7.649 | 6.306 |

The CPU is Ryzen 9 5900XT, pinned to four distinct physical cores, with runtime
dispatch and no `target-cpu=native`. Settings are H5/V2, 16-row slices,
deadzone quantization, per-precinct rate control with moved padding,
significance enabled and signs off. The presets also differ in colour
transform, so they do not isolate scheduling alone.

Each operation's measured mean is below the 16.67 ms frame period of 60 Hz
video for this input. That is evidence of processing headroom for these warm
RGB8 frame calls. It does not establish a sustained 1080p60 video deadline:
the input is a repeated still image, not a changing video sequence. Capture,
format conversion, network serialization, queueing, display and cold setup
are outside the measurement. Timing-round means/medians are not p95/p99
end-to-end video latency. Do not add the separately measured operations and
call the result a measured pipeline latency, or project these times to 4K or
10-bit 4:2:2.

The [extracted receipt](../benchmarks/frame_latency_1080p_2026-11-08.json)
retains unrounded means, medians, round counts and each original result's
SHA-256. These are the existing 2026-11-07 measurements at codec
`bebb7e3cb6e1d498dbf84883533ca72a437d81eb`, executable
`1efeeb2f8125bc7901dd18951640e67b9472bc072c521c7f3722e28513ec1552`.
They predate the subsequent correctness/allocation-error fixes; no new timing
run is implied by the extraction date. The timing report preserves raw data,
source identities, byte/pixel audits and same-binary variability controls.
Its whole-run resource receipt, covering both implementations and setup, is:

```text
run-heavy: done rc=0 3329s | peak-RSS 0.92GiB | min-avail 47545MiB | peak-load 2.63
```

## Current barriers

| Stage | Existing implementation | Missing for incremental delivery |
|---|---|---|
| Encoder input | `PlanesRef` validates complete strided planes; LowLatency transforms precincts while packing slices | Incremental row ownership and bounded transform lookahead |
| Encoder output | Slice jobs write disjoint windows, then join; `EncodedFrame::packets` is populated afterward | Ordered slice release while later slices are still processing, with output backpressure |
| Decoder input | Scans all slice ranges and validates EOC before unpacking | Resumable partial-header/precinct parsing and slice submission before EOC |
| Decoder reconstruction | Unpacks into frame coefficients, joins entropy work, then reconstructs rows | Overlap entropy/reconstruction, retain bounded coefficient/IDWT state and expose completed rows |
| Colour transforms | Per-precinct RCT has row reconstruction; other colour-transform paths retain whole-frame storage | Define and test which modes can emit rows incrementally; retain explicit frame buffering where required |
| Flow control | Synchronous complete-frame calls | A SansIO state machine for consumed input, output readiness, backpressure, end-of-input, errors and frame reset |

The relevant code is the product
[encoder](../rust/crates/zenjpegxs/src/encoder.rs),
[decoder](../rust/crates/zenjpegxs/src/decoder.rs),
[profile definitions](../rust/crates/zenjpegxs/src/types.rs) and the
[private packet collector](../rust/crates/zenjpegxs-test-ffi/src/stages/packet.rs).
`CpuProfile::LowLatency` describes internal DWT scheduling; it is not a promise
that the public API emits slices before a frame completes. `LowCpu` currently
precomputes whole-frame component coefficients before packing.

## Completion criteria

Initial implementation controls on 2026-11-08 validate two prerequisites, still
test-only: a pull encoder computes one slice per request and matches independent
C bytes across 48 configurations with changed/repeated input and abandoned-frame
recovery; a decoder reconstruction control retains only the current slice and
two previous precincts of coefficients and matches C pixels across 36 RGB8
V0/V1/V2, RCT and tail-height configurations. All 23 product unit tests pass on
native x86 after these controls. This is not yet a public incremental API or a
latency result. The bounded coefficient window is a storage-shape control, not
a measured peak-memory claim. Native wrapper receipt:

```text
run-heavy: done rc=0 8s | peak-RSS 0.35GiB | min-avail 48682MiB | peak-load 1.12
```

The next implementation step is to connect the existing slice/precinct work
to incremental input and ordered output, preserving bit-exact boundaries and
explicit mode restrictions. This needs an API review; the current assessment
adds no public API. Small slice heights alone do not remove the frame barriers.

Correctness must compare incremental and complete-frame bytes/pixels against
the independent C oracle across arbitrary chunk boundaries, strided output,
slice edges, vertical decomposition, partial final slices, errors and reuse.
Tests must exercise output stalls and end-of-input, and report a later frame
error explicitly if earlier output has already been delivered. Bounded working
storage must be measured rather than inferred from the API shape.

Latency validation then needs paced, changing video at actual resolution,
subsampling and bit depth. Record first input to first compressed slice,
first received bytes to first decoded rows, final-row completion, p50/p95/p99,
deadline misses and queue depth. Compare C and Rust under the same input pacing,
core budget and output backpressure. First-packet/first-row and end-to-end video
latency remain unmeasured; there is no evidence yet for a sub-millisecond claim.
