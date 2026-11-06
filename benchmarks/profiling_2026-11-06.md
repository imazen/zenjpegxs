# CPU, memory, causal and assembly attribution — 2026-11-06

This is attribution for one case, not a new representative speed comparison:
imazen-26 PNG-v3 photo 1003, 1024×768 RGB8, 4 bpp, LowLatency + RCT, one
physical core on Ryzen 9 5900XT. The [468-case zenbench baseline](performance_2026-11-06.md)
remains the elapsed-time result. Product code is unchanged from
`0034345234dfc9ce7d77aa38a882f3bf88854253`.

Missing coverage: these profiler findings have not been checked across the other
11 selected images, other geometries/presets/rates/core budgets, or other CPUs.
No optimized product patch or before/after speedup is claimed here.

All four arms verify their first and final encoded bytes or decoded pixels
against the frozen oracle fixtures. The [profiling harness](profiling.md) keeps
the existing C/Rust ownership and session semantics. No target-cpu=native was used.

## Warmed CPU counters

The following totals cover 100 loop frames, excluding construction, I/O, warmup,
verification and destruction. Counters ran at 100%, without multiplexing.

| Arm | Instructions | Cycles | Branches | Branch misses | Task clock, ms |
|---|---:|---:|---:|---:|---:|
| Rust encode | 31,200,042,957 | 7,689,347,537 | 4,949,486,184 | 53,444,086 | 1,635.03 |
| C encode | 6,582,902,667 | 2,474,836,118 | 513,546,776 | 13,055,784 | 571.87 |
| Rust decode | 16,248,714,064 | 5,734,904,966 | 2,943,276,386 | 61,270,582 | 1,217.73 |
| C decode | 4,918,258,995 | 1,572,210,807 | 375,320,631 | 6,352,642 | 390.01 |

Rust executes 4.74× the encoder instructions and 3.30× the decoder instructions
in this case. These are instruction ratios, not wall-clock speedups.

Separate AMD queue-pressure runs, also 100 frames with 100% counter runtime:

| Arm | Cycles | Load queue resource stalls | Store queue resource stalls | Instruction-cache pipe empty | Dispatch uop queue empty |
|---|---:|---:|---:|---:|---:|
| Rust encode | 7,728,704,537 | 158,075,100 | 194,478,798 | 2,929,262,868 | 257,325,969 |
| C encode | 2,449,235,449 | 50,923,863 | 51,263,142 | 1,362,853,495 | 76,757,868 |
| Rust decode | 5,651,211,910 | 58,860,120 | 60,984,010 | 1,964,897,666 | 258,868,675 |
| C decode | 1,570,120,601 | 18,400,259 | 36,836,129 | 888,425,157 | 44,847,358 |

Events: `de_dis_dispatch_token_stalls1.load_queue_rsrc_stall`,
`de_dis_dispatch_token_stalls1.store_queue_rsrc_stall`,
`ic_fetch_stall.ic_stall_any`, `de_dis_uop_queue_empty_di0`, all user mode.
They overlap and are not a complete frontend/backend taxonomy. In particular,
the instruction-cache event does not establish a frontend-bound percentage.
Generic backend-stall counters were unsupported and are not reported.

## Sampled CPU and memory

CPU stacks use 300 loop frames, user cycles at 997 Hz, with 16 KiB DWARF stacks.
Sample self percentages are descriptive for this recording:

- Rust encoder: `encode_slice` 37.12%, rate-control `budget` 21.63%, DWT input
  load 10.31%, DWT store 7.49%, V3 horizontal DWT 7.39%, memmove 4.48%, malloc 1.64%.
- Rust decoder: decode closure 58.12%, V3 horizontal inverse DWT 21.77%,
  memmove 8.34%, V3 output scaling 6.16%, malloc 0.28%.
- C encoder: BMI2 group packing 16.93%, precinct packing 12.17%, AVX2 horizontal
  DWT 11.28%, MSB computation 8.71%, AVX2 GCLI histogram 7.57%.
- C decoder: BMI2 group unpacking 14.43%, zero-prediction GCLI/significance
  11.73%, SSE4.1 dequantization 11.63%, scalar unary GCLI 9.40%.

Final-ELF `perf annotate` and `addr2line -i` resolve hot inlined encoder
instructions at `0x1cd598` and `0x1cd528` to `writer.rs:91`, called from
`pack.rs:147`: per-bit writes. The hot decoder instruction at `0x1b7116`
resolves to `quant.rs:43`, called from coefficient reconstruction; `0x1b70f9`
is its scalar coefficient iteration. Another sampled site, `0x1b68ac`, is
the unpacking path at `unpack.rs:177`. A large outer function therefore must
not be labeled entirely as unpacking or entirely as dispatch overhead.

AMD IBS memory recordings use a fixed 100,000-operation period on CPU 2.
Reports restrict samples to the workload PID, including its kernel work.
No lost samples were reported. Latency-weighted entries are concentrated in
memmove and the vertical transform kernels, chiefly L2-hit accesses. For example,
Rust encode entries include memmove/L2-hit 43.38% and V3 prediction/L2-hit 34.08%;
Rust decode includes memmove/L2-hit 48.36% and V3 odd reconstruction/L2-hit 31.40%.
These are memory-latency weights, not fractions of execution time or of all
memory accesses. They do not establish that DRAM bandwidth dominates.

## Allocations

Heaptrack wraps the executable directly. Totals include the process setup and
verification; encoders make N+2 calls and decoders N+1 calls for N loop frames.
The one-frame control uses the same executable and fixture as the ten-frame run.

| Arm | Allocation calls, 1 loop frame | Allocation calls, 10 loop frames | Additional calls for 9 frames | Peak tracked heap, 10-frame run |
|---|---:|---:|---:|---:|
| Rust encode | 76,729 | 306,760 | 230,031 | 6.17 MB |
| C encode, reusable output | 294 | 294 | 0 | 5.93 MB |
| Rust decode | 6,227 | 34,037 | 27,810 | 15.02 MB |
| C decode | 405 | 405 | 0 | 27.25 MB |

Rust encoder call stacks include DWT coefficient copies and GCLI allocation in
`DwtContext::store`; decoder stacks include the per-packet band vector in
`unpack_precinct`. These are concrete reuse candidates. Their CPU impact still
requires a measured patch: malloc's sampled self percentage is small, and
allocation also incurs initialization, copies and downstream cache effects.
Heaptrack's profiler-inclusive RSS is not a codec-only RSS measurement. Small
runtime/shutdown outstanding allocations are not assigned to the codec here.

## Attune, cargo asm and Coz

The product already uses attune/attuned dispatch. Runtime stacks and final-ELF
annotation confirm execution of V3 DWT, inverse DWT, scaling and prediction
kernels on this AVX2 CPU. `cargo asm` also inspected the V3 horizontal inverse
DWT library function. Its output contains vector arithmetic, permutations and
bounds-panic blocks. The final measured ELF's sampled inverse-DWT body includes
`vinserti128`, `vpblendd`, `vpaddd` and unpacking/shifting instructions. Cold
panic blocks are not evidence that bounds checks dominate execution.

Attune does not cover every hot operation: scalar per-bit packing, direct
rate-control cost scans and scalar dequantization remain visible targets. The
port's documented direct cost scans replace the C rate-control lookup strategy;
this is a potential algorithmic-work difference, not a measured standalone cause.

Built the upstream Coz profiler at `dfc22c6c6f54cfbf085199440089cb29552f67d6`,
using pinned LIEF/libelfin sources and the `coz` 0.1.3 Rust progress-point API.
Full-debug, instrumented 3,000-frame runs completed with exact output checks:

| Arm | Causal experiments | Progress hits inside experiments |
|---|---:|---:|
| Rust encode | 98 | 2,936 |
| Rust decode | 70 | 2,938 |

All 3,000 frame calls completed in each arm; hits outside experiment windows are
not included in the last column. Encoder selected lines include `writer.rs:91`
(13 experiments), DWT load/store and rate-control loops. Decoder selected lines
include `decoder.rs:762` (28 experiments), `quant.rs:43` (11), and inverse-DWT
composition. These are exploratory, sparse per-line experiments; no reliable
causal speedup percentage is claimed. The instrumented executable differs from
the counter/stack/heap executable and is not used for wall-clock comparisons.

## Reproduction and resource record

Profiling harness: `caeab2c95e6f`. C source and the two explicit Sd patches are
the same as the baseline. Counter/CPU/heap executable SHA256:
`c265c8a6c003cb02e9c3b0917536a384852edf18492f9df2adb341da1573660a`.
IBS uses the next harness binary, adding only workload-PID output; Coz uses
the optional progress-point build with full debug information. Their hashes,
commands and inputs are recorded with each run.

Artifacts: `/mnt/user/coefficient/output/zenjpegxs/profiling-2026-11-06/` on
tower, including raw recordings, reports, assembly, binaries, command/result
JSON and resource logs. This directory is separate from the immutable baseline.
Failed FIFO/IBS probes remain labeled and excluded.

The archive audit verified 26 completed recordings: eight counter runs, four CPU
stack recordings, four IBS recordings, eight Heaptrack runs and two Coz runs.
Binary hashes, frame/parity records and required recording files agree. The
190-file `SHA256SUMS` manifest has SHA256
`9775bd47bfd65c12b9a4979ff3b4aa4fc88a5fa8e07c21a6f687139ffab2ea49`.

Representative `run-heavy` trailers (profiler-inclusive process trees):

```text
stat-verified-v2.log, Rust encode:
run-heavy: done rc=0 5s | peak-RSS 0.03GiB | min-avail 47890MiB | peak-load 0.20
cpu-stacks-v2.log, Rust encode:
run-heavy: done rc=0 7s | peak-RSS 0.10GiB | min-avail 43744MiB | peak-load 0.14
allocations-v2.log, Rust encode:
run-heavy: done rc=0 0s | peak-RSS 0.10GiB | min-avail 47931MiB | peak-load 0.22
zenjpegxs-profile-ibs-heap-v4.log, Rust encode IBS:
run-heavy: done rc=0 9s | peak-RSS 0.03GiB | min-avail 43623MiB | peak-load 0.28
zenjpegxs-coz-encode-v4.log:
run-heavy: done rc=0 51s | peak-RSS 0.06GiB | min-avail 47818MiB | peak-load 0.73
zenjpegxs-coz-decode-alloc-control-v5.log, Coz decode:
run-heavy: done rc=0 37s | peak-RSS 0.06GiB | min-avail 47808MiB | peak-load 0.74
```

The C-reference profiling example passed clippy with warnings denied, including
the optional Coz feature. The instrumented release build passed. Product sources
and all established test expectations remain unchanged.
