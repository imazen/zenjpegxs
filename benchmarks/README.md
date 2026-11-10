# C / Rust frame-call comparison

[Visual i270 report](reports/i270_2026-11-09.html): chart, full table, qualification
counts and source receipt. This redraws the 2026-11-09 measurement; no new timings
are implied. Regenerate with `just benchmark-report` after installing
`tools/benchmark-report-requirements.txt`.

The [i270 RGB8 frame-call report](i270_frame_calls_2026-11-09.md) checks all 468
frozen configurations and reports only stages with 30/30 quiet rounds. Four-P-core
rates on the largest prepared geometries are 604.1 MP/s encode and 790.1 MP/s
decode, with 68/72 and 70/72 qualifying stages. Its C control is corrected 0.10;
the timing binary precedes the public package rename. The [earlier Ryzen report](current_vs_c_2026-11-07.md)
retains its original hardware/source scope. These comparisons cover RGB8 frame
calls, not subsampled/high-bit-depth video or sustained streaming deadlines.

The [streaming assessment](../docs/VIDEO-STREAMING.md) extracts the exact 1080p
frame-call timings, with [raw-result hashes and statistics](frame_latency_1080p_2026-11-08.json).
The frame-call runs time complete-frame calls. Separate packet/sequence controls
measure incremental output and changing-video deadlines; see the streaming
assessment for their dated scope. Open-pipe container tests check publication
boundaries; they are not numeric network/display latency measurements.
The [upstream test results](../docs/UPSTREAM-COVERAGE-PARITY.md)
are correctness evidence and must not be interpreted as latency measurements.

## Frozen protocol

`representative-selection.tsv` freezes 12 imazen-26 PNG-v3 sources: three each
from photos, screens, line/document, and mixed content. It retains original URLs
and file hashes. Inputs come from the validation-only collection whose source
commit is `187fbf338ce08e8e6654db7f04ddae58d5263da2`.

`tools/bench-inputs` decodes with zenpng and converts to opaque RGB8 with
zenpixels-convert. zenresize 0.3.1 resizes using Mitchell in linear light, keeping
aspect ratio, rounding dimensions to even numbers, and never upscaling. Long
edges are 64, 256, 1024, and 4096 pixels, capped at native size. Duplicate geometry
is emitted once. This yields 47 distinct inputs from the selected 12 sources.
The prep tool's local zenpng dependency was frozen at
`c461fde90bffeb4c750abc892296e8a4f333a6e5` for the dated run.

`tools/run-performance.py` freezes the entire plan before measuring. Rates are
2, 4, and 8 bits/pixel; the 64-pixel bucket uses 8 only because of fixed header
cost. Two valid presets are tested: LowLatency with RGB RCT, and LowCpu with
independent RGB planes. The C API rejects LowCpu with RCT. These presets do not
isolate the effect of CPU profile. All results compare identical C/Rust settings
within a cell. H5/V2, 16-row slices, deadzone quantization, per-precinct rate
control with moved padding, significance enabled, and sign handling off are fixed.
Coverage is RGB8; subsampled YCbCr, higher bit depths, other coding knobs, ARM,
and AVX-512 are outside this comparison.

The executable is a test-only example in zenjpegxs-cref. The dated timing runs use the pinned
reference plus its two documented Sd-row patches, CMake Release, NATIVE=OFF,
LTO=OFF, and runtime CPU_FLAGS_ALL. Rust uses workspace release settings (thin
LTO, one codegen unit), default features and runtime dispatch. Neither uses
`target-cpu=native`. Both implementations live in the same executable. This
compares the available release builds, rather than forcing identical compilers.
The current oracle additionally applies the short-first-slice correction;
see [the ordered patch list](../reference/patches/README.md). Do not attribute
that later oracle revision to the preserved timing executable.

One- and four-core budgets pin the calling thread before C session creation;
C workers must inherit that affinity. The C API's threads_num and Rust's threads
are 1 or 4 respectively. C can still create mandatory pipeline threads. CPU
budgets use distinct physical cores, not SMT siblings. Session construction,
input loading, input layout conversion, parity checks and file writes are outside
the measured frame calls. Encoder and decoder sessions persist across all timed
batches of a configuration. Native handles stay on their creating thread in
thread-local slots, without declaring them Send. Single synchronous frames are sent and received, without a queue of
multiple in-flight frames. This measures frame-call latency, not maximum pipeline
throughput.

Every cell checks C/Rust encoder bytes, persistent versus ordinary C encoding,
and decoded pixels before timing. Each timing arm warms and verifies its persistent session before its first batch.
C encoding is measured with a reused output buffer and with a fresh exact-size
allocation each frame; Rust returns an owned allocation. Decoding reuses output
planes on both sides. zenbench 0.1.11 interleaves arms for 30 rounds, with 100 ms
warmup and a 5 ms minimum sample target. Raw results, reliability flags, plans,
logs and encoded streams are retained. A cell runs in a fresh process. No speed
threshold or product default is derived from these results.

The optional `--reuse-output` protocol adds `Rust/reuse-output` encoding through
`Encoder::encode_into`. It records `protocol.json` version 6 and checks the exact
six-arm membership. Omitting the option retains the original five-arm protocol.
Both Rust encoder arms share the implementation and are checked against the same
C bytes. `just performance-reuse <binary> <inputs> <new-output> [--pilot]` runs
this comparison. The isolated profiler also accepts `rust-encode-reused` so
one-versus-ten-frame Heaptrack controls can measure actual real-image reuse.

`--reuse-output-only` (protocol version 7) uses one Rust encoder session and
measures reused output in place of the owned-output Rust arm. Both C controls
remain. This keeps the original benchmark's number of live Rust sessions and
worker pools. Use `just performance-reuse-only` for representative comparisons;
version 6 remains available as an explicit ownership-control experiment. The
comparison tool refuses to combine different ownership protocols.

Build with `just performance-build` and `just performance-input-build`. The driver
runs under run-heavy, serially on one host. Use a fresh output directory each time;
previous results and streams are never overwritten. Raw data over 30 KB lives
outside git. A dated report records the artifact location, binary hashes, source
identity, resource log and measured results.

The [2026-11-06 results](performance_2026-11-06.md) include all 468 configurations,
source/binary identities, timing-variance limits and the data-manifest hash.
The [optimized protocol-7 comparison](performance_2026-11-07.md) repeats the
same 468 configurations with reusable Rust output and a same-binary repeat control.
The [current-codec refresh](current_vs_c_2026-11-07.md) repeats all 468 cells after
the decoder inner-loop changes, retaining separate before/after controls and audits.
`just allocation-matrix <binary> <baseline-root> <new-output> <codec-source>`
uses that same frozen 468-cell plan for isolated Heaptrack controls. It requires
zero added allocation calls between one and ten loop frames for C/Rust reused
encode and decode, verifies C bytes/pixels, and retains traces, commands and
checksums. `--pilot` selects the existing four photo cells; `--resume` validates
completed artifacts and preserves unfinished attempts before rerunning them.
`just performance-audit <run>` checks every result/stream checksum, 30 rounds per
arm, cross-core byte identity and all prepared/source input hashes. The caller can
explicitly resume verified measurements with `just performance-resume`; it preserves
the frozen plan and failed-attempt artifacts and reruns every unfinished case.

Use the [profiling workflow](profiling.md) for isolated perf, IBS, Heaptrack,
Coz and assembly attribution. The [2026-11-06 profiles](profiling_2026-11-06.md)
separate those observations from the representative wall-clock comparison.


`just performance-driver-control` checks that a rejected result preserves its
raw files and marks progress failed before exiting. It does not relax round,
arm-membership or reliability validation. The allocation matrix also preserves
Heaptrack's Massif snapshots and records their maximum reported heap bytes;
these include setup and are separate from allocation-call differences.


Use `--case <exact-frozen-case-name>` with the allocation driver for an explicit
one-cell regression control. It is mutually exclusive with `--pilot`; omitting
both still requires all 468 configurations. Metadata requires a full source SHA.
`just optimization-archive` hashes the completed raw archive and refuses changed
files or incomplete required progress gates. Its progress/index files explicitly
list the metadata excluded from the self-referential checksum manifest.

The public package is now named `jpegxs`. Historical reports preserve their
original package names, source revisions and commands. Current commands use
`cargo ... -p jpegxs`; repository paths and private C test adapters retain their
existing names.

The [2026-11-10 contract refresh](contracts_2026-11-10.json) records paired
zenpixels/zencodec pins, container controls and a native macOS ARM64 CLI rerun.
These are correctness checks, not throughput measurements.
