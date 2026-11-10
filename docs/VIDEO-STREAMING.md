# Video streaming and latency

The draft [packet API](PACKET-API.md) now emits ordered header/slice packets,
frames arbitrarily chunked concatenated codestreams, and reconstructs strided
row strips before EOC. API review is [PR 2](https://github.com/imazen/zenjpegxs/pull/2).
The private upstream adapter invokes incremental reconstruction directly;
35 selected original cases pass, including Valgrind with zero errors and zero
definite/indirect leaks. These focused results do not refresh the older full
upstream ledger or prove every malformed-stream path.

## Sustained changing-video control

The [2026-11-09 receipt](../benchmarks/streaming_sequence_2026-11-09.json)
retains all nine balanced burst/paced runs on four physical Ryzen 9 5900XT
cores. Source is the first 60 native 1920×1080 8-bit YUV422 frames from the
public [touchdown clip](https://media.xiph.org/video/derf/y4m/touchdown_pass_1080p.y4m),
with frozen input and binary hashes, 4bpp, 16-row slices and two-packet decoder
batches. Source timing is 30000/1001 fps; the paced experiment replays at 60 Hz.
Complete source planes and independent scalar-C pixels are prepared before
timing. Every emitted byte and completed pixel is checked.

Each paced arm has 1,200 frames per launch, three launches, with C/Rust order
alternated. Rust final-row medians are 8.846/8.794/8.756 ms; C controls are
6.424/6.165/6.128 ms. Across 3,600 paced frames, Rust misses three deadlines
and C misses zero. Arrival lateness contributes to the deadline test; queued
work is retained rather than dropped. Rust's combined first-row median is
0.4117825 ms. The C API exposes frame completion, so there is no measured
C first-row comparison. Earlier short zero-miss controls do not establish
sustained deadline parity.

This is a persistent encode-to-decode packet pipeline, not capture-to-display
latency or a framework/transport measurement. Both endpoints share a four-worker
pool; five reusable transport buffers allow one frame in flight. The resource
receipt includes preloaded inputs and goldens, not isolated codec working memory:

```text
run-heavy: done rc=0 199s | peak-RSS 0.56GiB | min-avail 48147MiB | peak-load 2.95
```

## Earlier incremental latency pilot

A 30-round interleaved C/Rust pilot uses the same 1920×1080 RGB8 input 8201,
4 bpp, LowLatency/RCT, H5/V2 and 16-row slices on Ryzen 9 5900XT. Both codecs
are restricted to four physical cores. Median milliseconds:

| Operation | Rust | C |
|---|---:|---:|
| Encode first slice | 0.346 | 0.197 |
| Encode final packet | 6.420 | 5.895 |
| Burst decode final rows | 4.151 | 4.104 |
| Combined pipeline first rows | 0.504 | not exposed by C's public packet API |
| Combined pipeline final rows | 10.457 | 7.117 |

Rust's combined stages share one four-worker Rayon pool. Its default separate
pools instead measure 11.902 ms, versus a 6.821 ms C control in that separate
launch. Do not combine those launches. The shared-pool control is an application
runtime choice supported by the codec; it is not the default session runtime.

Every encoded packet matches independent C bytes and every completed frame
matches C pixels, including padding. The pipeline transports packets through
bounded reusable buffers, allows one frame in flight, and waits for final rows.
Constructors and two warmup frames are outside timing. C's packet decoder only
reports complete frames, so no C first-row time is inferred.

The [pilot receipt](../benchmarks/streaming_latency_pilot_2026-11-08.json)
retains log hashes, medians, nearest-rank p95/p99 and resource lines. It is
preliminary evidence: the build preceded the final lint-only benchmark edits,
and has no sealed source archive. A reproducible frozen cohort, changing-video
pacing, queue-depth/deadline statistics, additional formats/resolutions and
framework transport measurements remain required. Do not extrapolate to 4K,
10-bit 4:2:2 or network/display latency. Both launches report:

```text
run-heavy: done rc=0 2s | peak-RSS 0.09GiB | min-avail 48926MiB | peak-load 0.85
run-heavy: done rc=0 2s | peak-RSS 0.09GiB | min-avail 48913MiB | peak-load 0.78
```

## Batched GCLI follow-up (2026-11-09)

The encoder now reduces coefficient groups with an attune SIMD kernel. Its
integer-to-float conversion is exact over the complete 16-bit merged range;
the exponent gives the same GCLI as scalar C. Exhaustive C comparisons cover
all 65,536 values in each of four coefficient positions, sign-only groups,
and widths 0–257. All four selected GCLI/significance controls pass on native
x86 (seven dispatch permutations) and ARM (nine). ARM product/all-target tests
and strict x86 workspace Clippy also pass.

Three paired warm pipeline launches compare the previous binary with this
kernel, retaining the cooperative shared-pool control. Median milliseconds:

| Pair | Rust before | C before control | Rust after | C after control |
|---|---:|---:|---:|---:|
| 1 | 10.164 | 7.001 | 9.254 | 7.143 |
| 2 | 10.623 | 8.059 | 9.581 | 7.642 |
| 3 | 11.375 | 8.167 | 9.473 | 7.541 |

The improvement persists across the paired launches, while C variability remains
visible and the pipeline still trails C. The input and four-core configuration
are the same repeated RGB8 pilot described above. These are separate cohorts,
not changing-video, network or deadline measurements. The
[receipt](../benchmarks/gcli_streaming_2026-11-09.json) retains both binary hashes,
source hashes, all six log hashes, tail statistics and resource receipts. Each
paired launch uses at most 0.09 GiB peak RSS according to `run-heavy`.

Validation resource receipts:

```text
x86 C controls: run-heavy: done rc=0 36s | peak-RSS 0.36GiB | min-avail 47758MiB | peak-load 2.21
ARM C controls: run-heavy: done rc=0 93s | peak-RSS 0.35GiB | min-avail 26206MiB | peak-load 8.64
ARM product: run-heavy: done rc=0 31s | peak-RSS 0.35GiB | min-avail 27215MiB | peak-load 8.22
x86 Clippy: run-heavy: done rc=0 12s | peak-RSS 0.40GiB | min-avail 48558MiB | peak-load 0.73
```

## i270 native controls (2026-11-09)

Intel Core Ultra 7 270K Plus passes 29 product units, the special-stream C
identity target and four worker controls with the current GCLI kernel:

```text
run-heavy: done rc=0 14s | peak-RSS 0.43GiB | min-avail 25269MiB | peak-load 1.06
```

Three four-P-core shared-pool pipeline launches measure Rust/C medians of
7.830/5.155, 11.094/8.953 and 10.952/8.685 ms for the same repeated 1080p RGB8
input. Each arm completes 30 rounds with packet/pixel identity. The separate-pool
control measures 11.892/5.499 ms. A post-run one-second process CPU audit finds
four background training workers active. Quiet-host isolation is not established:
retain all launches as contended controls and do not select the fastest launch
as a final performance comparison. The
[receipt](../benchmarks/streaming_i270_controls_2026-11-09.json) preserves all four
cohorts, source/binary/input identities and each resource line.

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

## Remaining work

- Reduce the measured combined pipeline gap; isolated codec throughput alone
  does not establish pipeline parity.
- The current codec passes the refreshed complete native upstream gate: 4,870
  Rust cases and 53 C controls, zero failures/skips. See the [receipt](../benchmarks/upstream_streaming_native_2026-11-08.json).
  Native ARM passes 29 product units, the C special-stream target and four worker
  controls. Corruption replay and final memory/other portability refreshes remain.
- Measure paced changing video at its actual format and size, first rows,
  final completion, queue occupancy and deadline misses against C.
- FFmpeg MP4/Matroska/MPEG-TS and progressive GStreamer have independent
  byte/pixel controls; live MP4/Matroska publish each complete frame without
  waiting for another input frame. See [framework results](FRAMEWORK-INTEGRATION.md).
  Framework latency, interlaced controls and MTL ST 2110-22 remain. The C wrappers
  submit complete frames, so their baseline differs from the SDK slice API.
- Incremental input row submission is separate from the current complete
  borrowed-plane submission model. Whole-frame colour transforms still retain
  frame storage and release rows at completion. Lossless packet framing works;
  packet decoding retains C's lossless/variable-size restriction.

The refreshed full native gate records:

```text
run-heavy: done rc=0 1012s | peak-RSS 0.41GiB | min-avail 47759MiB | peak-load 2.22
```

Native ARM product/all-target controls record:

```text
run-heavy: done rc=0 56s | peak-RSS 0.39GiB | min-avail 27157MiB | peak-load 8.19
```
