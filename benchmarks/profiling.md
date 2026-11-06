# Profiling persistent frame calls

Use the [real-image baseline](performance_2026-11-06.md) for elapsed-time claims.
Profiler runs attribute work; their elapsed times include profiler overhead and
must not be substituted for zenbench results.

`just profile-build` builds the existing performance example with a separate
fixed-frame profiling mode. Normal zenbench operations are unchanged. Profiling
uses the frozen input and already verified C stream from the baseline archive.
It verifies encoder bytes or decoder pixels before and after its fixed loop.
Both C and Rust retain their codec session between calls. C encoding reuses its
output; `c-encode-owned` is the additional fresh-output control. Rust encoding
returns owned output. Both decoders reuse output planes.

Run on an eligible idle benchmark host with the same physical-core budget as
the baseline. Serialize all builds and profiler jobs with other heavy work.
The commands below run under `run-heavy`; save full stdout/stderr separately.
Choose fresh tags and log paths because results are protected artifacts.

```sh
# BINARY: copied performance example; BASELINE: immutable baseline archive
# OUTPUT: a separate profiling artifact directory, outside the baseline
just profile prepare "$BINARY" "$BASELINE" "$OUTPUT" rust-encode 1 pixels
just profile stat "$BINARY" "$BASELINE" "$OUTPUT" rust-encode 100 instructions
just profile cpu "$BINARY" "$BASELINE" "$OUTPUT" rust-encode 300 stacks
just profile memory "$BINARY" "$BASELINE" "$OUTPUT" rust-encode 300 ibs
just profile heap "$BINARY" "$BASELINE" "$OUTPUT" rust-encode 10 allocations
just profile-analyze "$OUTPUT" first
```

Repeat for `c-encode`, `rust-decode` and `c-decode`. The Python driver also
accepts image, size, bitrate, profile and core-budget arguments. Its default
selection is image 1003, 1024×768, 4 bpp, LowLatency with RCT, one core.
Every run records command, input/stream/binary hashes, workload PID, progress,
frame count and parity status.

`perf stat` and `perf record` start disabled and use acknowledged FIFO control
around only the warmed frame loop. Input reads, layout conversion, construction,
warmup, verification and destruction are excluded. Events inherit into the C
workers. Check that counters actually ran and did not multiplex before comparing
them. The runner rejects unsupported or uncounted events. FIFO acknowledgements
from perf 7 can include NUL padding.

AMD IBS requires CPU-wide recording on the measured Zen 3 host. It rejects
user-only recording there. Use the recorded workload PID when reporting memory
samples; `analyze-profile.py` does so. Those samples include kernel work by that
PID. Their latency weights are not CPU-time percentages. Keep failed probes
separately and do not include them in findings. Unsupported generic stall
counters do not establish a backend-bound fraction; AMD queue-pressure and
instruction-fetch events overlap and must not be added into one stall fraction.

Heaptrack wraps the workload executable itself. Its reports include fixture
setup, codec construction, warmup, the fixed loop, final verification and
destruction. With N loop frames, encoders are called N+2 times and decoders N+1
times. Total allocation counts are not per-frame counts. Report tracked peak
heap separately from profiler-inclusive RSS. Rust runtime or profiler shutdown
allocations need a runtime control before assigning ownership to the codec.

## Causal and assembly checks

The C-reference crate's optional `profiling-coz` feature adds only a frame
progress point in the profiling harness. It does not instrument the product or
the normal zenbench path. Build with full debug information for source attribution:

```sh
just profile-build profiling-coz 2 "$HOME/tmp/profile-coz-build.log"
just coz-build "$COZ_SOURCE" "$COZ_WORK" "$COZ_INSTALL" "$HOME/tmp/coz-build.log"
just profile coz "$BINARY" "$BASELINE" "$OUTPUT" rust-encode 3000 causal "$COZ_INSTALL/bin/coz"
```

`build-coz.py` pins the profiler and its LIEF/libelfin sources, records downloaded
archive hashes and builds into a user prefix. It does not install globally or
modify third-party sources. The Rust dependency is `coz` 0.1.3. Require nonempty
causal experiments and hits at `jpegxs-frame`, not merely a successful launch.
Sparse exploratory line experiments nominate targets; they do not prove an
achievable optimization speedup. Check the actual patch with interleaved
zenbench arms, identical frame/pixel gates, repeated process launches and null
controls when layout noise is material.

```sh
just profile-asm __attune_k_idwt_h_v3 "$HOME/tmp/idwt-v3.asm"
```

This cargo-asm recipe inspects library code generation. Also inspect the measured
ELF with `objdump` or `perf annotate`; thin LTO may change the final composition.
Sampled V3 kernel symbols establish that runtime AVX2 dispatch executes. Seeing
vector instructions does not establish that scalar setup, slice checks, gathers,
bit packing or allocation costs are negligible. Conversely, cold bounds-panic
blocks in assembly do not prove that bounds checks dominate runtime.

This follows the useful lessons from zenav1-svt: inspect dispatch and orchestration
as well as SIMD bodies, measure allocation/copy traffic, preserve byte hashes,
and validate profiler-led changes with wall-clock measurements.
