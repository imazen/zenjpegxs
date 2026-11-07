# Allocation, locality and CPU optimization

User objective: **cleanly optimize this codec to the same number of allocs,
better memory locality and optimization as the C version**. The full allocation,
timing and input/stream audits pass. Allocation parity is established; CPU
optimizations improve locality, with the timing gaps below still explicit.

The [initial profiles](profiling_2026-11-06.md) and
[representative baseline](performance_2026-11-06.md) remain immutable. New
artifacts live on tower at
`/mnt/user/coefficient/output/zenjpegxs/optimization-2026-11-06/`.
Sources are built on i270; measurements run serially on Ryzen 9 5900XT with
the same physical-core budgets and runtime dispatch as the baseline.
The [sealed archive pointer](optimization_2026-11-07.pointer.md) records the
final manifest and completed evidence gates.

## Completion requirements

- Measure construction and steady-state allocations separately against C, using
  matching ownership controls. Reuse decoder coefficients, transform buffers,
  packet metadata, encoder precinct/rate-control buffers and scheduling state.
  Moving all allocation into an oversized constructor does not establish better
  memory locality or acceptable memory consumption.
- Keep returned encoder ownership costs explicit: the existing API returns two
  owned vectors, whereas C's ordinary API reuses caller buffers. Reaching zero
  encoder output allocations requires a separately approved additive public API;
  the existing API and its packet-boundary contract must remain supported.
- Measure memory traffic/locality and CPU work after the allocation changes,
  then improve the hot packing, dequantization and rate-control paths. Validate
  real elapsed time with zenbench, C controls, repeated launches and unchanged
  content/settings. Profiler results alone do not establish a speedup.
- Preserve byte/pixel identity, changed/repeated-frame behavior, strided output,
  error recovery, supported coding modes, no_std/WASM and worker configurations.
  Run the existing identity suites and special-stream gates without weakening
  assertions or adding skips. Native ARM and runtime-dispatch evidence must be
  refreshed for changed hot kernels.
- Re-run the representative comparison and allocation controls across its
  configurations before making a broad comparison with C. A single photo pilot
  is insufficient completion evidence for this objective.

## Packet membership investigation

The first change removes allocation for repeated packet-band membership lists.
The original traversal order and invalid-band rejection remain part of the
contract. Both a bounded-array version and a filtering-iterator version passed
the 1,404/1,404 entropy/rate-control identity cells and workspace tests.

For photo 1003, 1024×768, 4 bpp, LowLatency + RCT, one core, the array version's
one-versus-ten-frame Heaptrack controls measured:

| Arm | Calls, 1 loop frame | Calls, 10 loop frames | Additional calls for 9 frames |
|---|---:|---:|---:|
| Rust encode | 69,819 | 279,114 | 209,295 |
| Rust decode | 1,621 | 8,695 | 7,074 |
| C encode | 296 | 296 | 0 |
| C decode | 407 | 407 | 0 |

This removes 2,304 allocation calls per additional frame on each Rust side,
compared with the earlier controls, leaving 23,255 encode and 786 decode.
These are measured differences between complete runs, not constructor counts
divided by a frame count. Setup includes PID recording added to the driver.

The array version showed a four-core encoder slowdown in the first pilot.
The iterator variant showed mixed results across repeated process launches,
including a large spread in LowCpu/four-core medians. Neither establishes a
wall-clock win. Their artifacts are retained separately. The current candidate
precomputes compact packet membership with immutable picture geometry, avoiding
both repeated filtering and per-packet stack initialization.

Pilot cells are frozen at the existing `--pilot` settings: one photo, 4 bpp,
both valid presets and one/four physical cores. Each arm keeps 30 interleaved
zenbench rounds. Repeated before/after reports preserve the movement of C arms
and verify identical encoded stream hashes; they are descriptive, not population
confidence intervals.

## Retained decoder arenas

The decoder now retains its frame coefficient storage, range table, entropy
contexts, reconstruction contexts, RCT row scratch and whole-frame transform
planes. Borrowed entropy jobs use disjoint contiguous frame slices rather than
allocated job groups. An error returns the arenas to the decoder; buffers that
previously started zeroed are reset before reuse. Explicit worker budgets avoid
an unnecessary OS parallelism query.

For the same photo/size/rate, one-versus-ten-frame Heaptrack controls measured:

| Preset | Cores | Rust calls, 1 loop frame | Rust calls, 10 loop frames | Rust calls per added frame | C calls per added frame |
|---|---:|---:|---:|---:|---:|
| LowLatency + RCT | 1 | 252 | 252 | 0 | 0 |
| LowLatency + RCT | 4 | 869 | 1,175 | 34 | 0 |
| LowCpu, independent RGB | 1 | 246 | 246 | 0 | 0 |
| LowCpu, independent RGB | 4 | 939 | 1,479 | 60 | 0 |

These totals include harness setup and the first warmed decode. They are not
constructor-only allocation counts. The retained single-core buffers therefore
match C's zero *incremental* allocation result on these two cases. This is not
yet allocation parity across the full evaluation set or worker configurations.
Four-core scoped worker creation remains to be replaced with retained scheduling.
Many separate entropy-band buffers also remain candidates for contiguous slabs.

The new reuse regression compares against the independent C decoder over 28
format/depth/proxy/worker configurations. Each decodes changed content, rejects
a malformed second precinct after entropy work has begun, and then decodes the
original frame again. Strided output padding is included in pixel comparisons.
The 1,728/1,728 CPU-profile identity cells, 200-case special-stream gate and
workspace checks pass with the retained arenas.

Pilot wall-clock results remain descriptive and mixed. The first retained-arena
pilot's decoder before/after median ratios are 1.049/1.096 for LowLatency on
one/four cores and 1.126/1.168 for LowCpu. C controls move too, and repeated
launches are required before assigning a stable speedup. LowCpu/four-core
encoder timing varies substantially among these builds despite no DWT or
rate-control algorithm change; it remains an unresolved performance finding,
not a claimed improvement. Encoder arena reuse and follow-up CPU attribution
are still required by the objective.

Retained-decoder validation resource trailer:

```text
run-heavy: done rc=0 23s | peak-RSS 0.39GiB | min-avail 26320MiB | peak-load 1.20
```

An analysis-driver attempt initially treated a completed zenbench directory as
a profiler case. It now distinguishes the two progress schemas. A later preset
control lacked its independently decoded pixel fixture; the driver now prepares
that fixture in a separate C-only process before starting a profiler and records
its command and hash. The failed attempts are retained; completed runs were not
repeated or overwritten to hide a failure.

## Contiguous entropy storage

Decoder precinct coefficients, GCLI and significance data now occupy three
contiguous slabs per entropy context. Band layouts retain ranges; the entropy
phases borrow disjoint typed views. No pointers, self-references, interior locks
or unsafe code were introduced. Precinct swaps move storage and layouts together.

The one-loop-frame process allocation totals fell from 252 to 78 (LowLatency,
one core), 869 to 173 (LowLatency, four cores), 246 to 72 (LowCpu, one core),
and 939 to 243 (LowCpu, four cores). This reduces cold allocation as well as
retaining zero incremental allocation on one core; it does not merely move the
former per-band allocations into initialization. Scoped scheduling still accounts
for the measured 34/60 incremental calls on four cores at this stage.

The slab version passes 1,488/1,488 format/depth/rate matrix cells, the reused
decoder recovery test, the special-stream gate, clippy with denied warnings and
workspace tests. Its validation resource trailer is:

```text
run-heavy: done rc=0 21s | peak-RSS 0.40GiB | min-avail 26634MiB | peak-load 0.95
```

## Retained native scheduling

Native std builds now use a per-session
[rayon-core 1.13.0 pool](https://docs.rs/rayon-core/1.13.0/rayon_core/struct.ThreadPool.html)
with stack-owned `join` jobs over disjoint buffers. No per-frame task vectors,
scoped OS threads or global pool are needed. Both decoding phases use one pool
size, including frames with fewer slices than components. Automatic worker
selection resolves at construction; WASM/no_std retain serial execution. Panic
recovery preserves the previous frame-error mapping and the sessions' Send,
Sync and unwind auto-traits.

Measured one-versus-ten-loop-frame controls for the same photo:

| Preset | Cores | Rust total calls, 1 / 10 frames | C total calls, 1 / 10 frames | Additional calls for 9 frames, Rust / C |
|---|---:|---:|---:|---:|
| LowLatency + RCT | 1 | 78 / 78 | 407 / 407 | 0 / 0 |
| LowLatency + RCT | 4 | 186 / 186 | 564 / 564 | 0 / 0 |
| LowCpu, independent RGB | 1 | 72 / 72 | 391 / 391 | 0 / 0 |
| LowCpu, independent RGB | 4 | 204 / 204 | 547 / 547 | 0 / 0 |

Thus all four measured decoder configurations match C's zero steady-state
allocation, with lower whole-process totals including initialization. Wider
image/setting coverage and post-change memory-access attribution remain required.
A separate 3,000-frame four-core parity run verified all five live workload
threads had affinity exactly CPUs 2–5; its PID and masks are retained in
`affinity-audit.json` with that run.

The recovery regression now also exercises automatic worker selection: 42
format/depth/proxy/worker configurations. The 1,728/1,728 CPU-profile identity
cells and workspace/special-stream checks pass. Explicit worker-panic recovery
and public auto-trait checks pass. The validation resource trailer is:

```text
run-heavy: done rc=0 22s | peak-RSS 0.40GiB | min-avail 26319MiB | peak-load 1.60
```

The latest four-cell zenbench pilot has decoder before/after median ratios
1.003/1.032 for LowLatency and 1.050/1.292 for LowCpu on one/four cores. These
are single candidate launches compared with two baseline launches, not a broad
or statistically established speedup. The earlier large LowCpu/four-core encoder
slowdown did not recur in this binary (its descriptive ratio is 1.037). That
reinforces the need for paired controls and CPU attribution before assigning
layout-sensitive timing movement to an allocation change.

No-std clippy and library checks for WASM, WASI, AArch64, ARMv7 and i686 pass
with the optional native worker dependency. These are compilation checks;
post-change native ARM and WASI runtime gates are still outstanding.

## Retained encoder scratch

The encoder now retains per-worker precinct state, rate budgets, coefficient
scratch, slice lengths, LowCpu component arenas and a native worker pool.
Coefficient/GCLI/significance and prediction buffers resize fallibly and reuse
capacity. Cache tags and frame metadata reset to the same initial values before
reuse. Packet boundaries are built directly into the returned vector; temporary
job/result/range vectors were removed. Unused RCT arenas and unused LowCpu
slice-worker DWT arenas are no longer allocated.

Same-photo one-versus-ten-loop-frame controls:

| Preset | Cores | Rust calls, 1 / 10 loop frames | Added calls per frame | C owned-output added calls per frame |
|---|---:|---:|---:|---:|
| LowLatency + RCT | 1 | 534 / 552 | 2 | 1 |
| LowLatency + RCT | 4 | 2,049 / 2,067 | 2 | 1 |
| LowCpu, independent RGB | 1 | 22,542 / 22,560 | 2 | 1 |
| LowCpu, independent RGB | 4 | 22,632 / 22,650 | 2 | 1 |

The two remaining allocations correspond to the existing API's owned byte and
packet-range vectors. C's extra owned-output control returns only fresh bytes.
Its ordinary reusable-output API adds zero. This is not yet complete allocation
parity: an approved reusable-output API is needed for that comparison, and the
LowCpu initialization totals remain much higher than C's. Retaining a whole
frame of fragmented precinct objects is an explicit remaining locality problem.
The next storage change replaces that representation with contiguous component
coefficients and bounded worker-local rate-control state.

The 1,728/1,728 CPU-profile identity gate, including changed/repeated input frames,
workspace tests and special streams pass with this encoder change. Resource log:

```text
run-heavy: done rc=0 22s | peak-RSS 0.40GiB | min-avail 25691MiB | peak-load 1.24
```

The tested [output-reuse method](../docs/ENCODER-OUTPUT-REUSE.md) factors a
shared helper used by the existing encoder. Its one-versus-ten-frame
allocation controls add zero calls on both presets and core budgets, including
changed input. Public exposure was subsequently approved and merged through
[API-review PR 1](https://github.com/imazen/zenjpegxs/pull/1); this result
does not establish low cold allocation or a real-image wall-clock improvement.

## Component-major LowCpu frame

LowCpu now stages coefficients in one contiguous component-major allocation.
Component transforms run over disjoint regions in the retained worker pool;
slice workers retain bounded precinct metadata instead of allocating one metadata
object and many band buffers per frame precinct. One pool budget covers both
stages, including tiny frames with fewer slices than components.

For the same photo control, LowCpu one-loop-frame totals fell from 22,542 to
538 allocation calls on one core, and from 22,632 to 2,041 on four cores.
Ten-loop-frame totals are 556 and 2,059: the existing owned API still adds exactly
two calls per frame. Separate per-band buffers remain a cold-allocation target,
especially with four workers. This stage still copies component coefficients
into worker-local precinct storage before packing.

The 1,728/1,728 profile gate, changed/repeated-frame output-reuse controls,
workspace tests and special streams pass. The four-cell pilot's encoder
before/after median ratios are 1.078/1.157 for LowLatency and 1.614/2.871 for
LowCpu on one/four cores. These compare one candidate launch against two
baseline launches; a representative repeated comparison remains outstanding.

```text
run-heavy: done rc=0 26s | peak-RSS 0.40GiB | min-avail 26320MiB | peak-load 1.03
run-heavy: done rc=0 22s | peak-RSS 0.17GiB | min-avail 47621MiB | peak-load 1.10
```

## Contiguous rate-control storage

Encoder precincts now own contiguous coefficient, GCLI, significance and optional
prediction slabs. Band/cache metadata stores ranges. Prediction storage covers
both cache entries by geometry rather than allocating when a particular search
path first visits them. DWT staging copies a whole component region, replacing
many separately allocated line copies. Unused prediction slabs remain empty.

Same-photo owned-output process controls:

| Preset | Cores | Rust calls, 1 / 10 loop frames | Added calls per frame |
|---|---:|---:|---:|
| LowLatency + RCT | 1 | 78 / 96 | 2 |
| LowLatency + RCT | 4 | 225 / 243 | 2 |
| LowCpu, independent RGB | 1 | 82 / 100 | 2 |
| LowCpu, independent RGB | 4 | 217 / 235 | 2 |

The measured initialization-inclusive totals are now below the corresponding C
owned-output controls (297, 342, 816 and 816 calls for one loop frame). The
returned packet vector is the explicit extra ownership cost of `encode`; the
approved `encode_into` method retains it. These four controls do not establish
construction bounds for every slice geometry or mode.

The 1,404/1,404 entropy/rate-control gate, the 1,154 reused-output configuration
controls, workspace checks and special streams pass with this storage change.

```text
run-heavy: done rc=0 26s | peak-RSS 0.40GiB | min-avail 26458MiB | peak-load 0.94
```

Baseline validation resource trailer:

```text
run-heavy: done rc=0 30s | peak-RSS 0.67GiB | min-avail 26209MiB | peak-load 1.49
```

Array validation and pilot resource trailers (profiler and both codecs share
their process tree; these are not per-codec memory measurements):

```text
run-heavy: done rc=0 23s | peak-RSS 0.39GiB | min-avail 26685MiB | peak-load 1.28
run-heavy: done rc=0 24s | peak-RSS 0.17GiB | min-avail 47739MiB | peak-load 1.72
run-heavy: done rc=0 23s | peak-RSS 0.17GiB | min-avail 47896MiB | peak-load 1.83
```

## Grouped packing and exact rate-control tables

The approved reusable output API is public through PR 1. The optional six-arm
protocol adds actual `Rust/reuse-output` encoder timing beside both owned-output
controls and C reuse. The historical five-arm protocol remains unchanged. Its
new artifact validator checks exact arm membership, thirty rounds, stream
hashes and cross-core byte identity. Two local i270 probes were refused by
zenbench's hybrid CPU placement gate before timing; their failed artifacts
remain under `/mnt/v/output/zenjpegxs/optimization-2026-11-07-i270/` on i270.
Thread affinity alone did not establish the hard CPU boundary zenbench requires.
No unrestricted-placement override was used. Successful measurements below
use the original r5900xt host and its homogeneous CPU topology.

Coefficient packing now transposes four sign-magnitude coefficients into
bitplanes and appends groups through the existing 32-bit accumulator. Tail
coefficients are zero padded. Rate control derives exact costs for all sixteen
truncation levels from GCLI and weighted significance histograms, once per
precinct line. Deadzone full-sign counts also use a coefficient histogram;
uniform full-sign counting retains its exact quantizer calculation. The
original two-entry cache traversal and cache-hit behavior remain intact.

For photo 1003, 1024×768, 4 bpp, LowLatency/RCT, one core, `perf stat` records
these measured work windows of 300 reused-output frames:

| Implementation stage | Instructions | Cycles | Branch misses |
|---|---:|---:|---:|
| Before grouped packing | 90,027,111,780 | 21,377,036,733 | 142,687,949 |
| Grouped packing | 79,066,731,504 | 19,350,497,384 | 117,109,838 |
| Plus rate-control histograms | 62,421,957,480 | 15,766,210,147 | 94,937,493 |

All windows check C bytes before and after; no product timers were added.
These counters describe one preset and image, not the representative subset.
The four-cell zenbench pilot compares two before launches with one histogram
candidate launch. Encoder reused-output before/after median ratios are
1.353/1.641 for LowLatency and 1.398/1.250 for LowCpu on one/four cores. C reuse
controls moved 1.247/0.991 and 1.033/1.014 respectively. These remain pilots:
small changes and their attribution require repeated/representative evidence.
Grouped packing alone had a mixed repeated pilot, including a 0.870 ratio for
LowLatency four-core reuse; the combined candidate is therefore assessed as a
whole, and that intermediate result is retained rather than reported as a
uniform speedup.

Artifacts: `pilot-reuse-before-{1,2}`, `pilot-pack-planes-{1,2}`,
`pilot-rc-histogram-1`, their `compare-*.json` records, and
`1003-1024x768-b4-p0-t1-rust-encode-reused-stat-{pack-before,pack-after,rc-histogram}`
under the optimization archive on r5900xt/tower. Source stages are d270c1c1,
57ad6e41 and 243145f4; each command record includes the measured ELF hash.
Workspace tests, special streams and 1,404/1,404 entropy/rate-control cells pass
with both algorithm changes. Resource trailers:

```text
run-heavy: done rc=0 24s | peak-RSS 0.40GiB | min-avail 26078MiB | peak-load 1.29
run-heavy: done rc=0 26s | peak-RSS 0.40GiB | min-avail 26395MiB | peak-load 0.85
run-heavy: done rc=0 24s | peak-RSS 0.17GiB | min-avail 47886MiB | peak-load 0.97
run-heavy: done rc=0 5s | peak-RSS 0.03GiB | min-avail 48077MiB | peak-load 1.04
run-heavy: done rc=0 5s | peak-RSS 0.03GiB | min-avail 48079MiB | peak-load 0.76
run-heavy: done rc=0 3s | peak-RSS 0.03GiB | min-avail 48067MiB | peak-load 0.71
```

## Attuned deadzone reconstruction

The deadzone inverse quantizer now works on sixteen coefficients through an
attune/magetypes family, retaining a scalar tail. GCLI comparison still uses
the C signed-byte interpretation, and sign-only negative zero remains unchanged.
A direct scalar-C control exercises every GTLI, lengths 0–257, zero/sign-only
coefficients and the complete GCLI byte domain across available dispatch
permutations. The existing general quantizer test and the 1,404-cell frame gate
remain strict. Uniform reconstruction retains its previous scalar algorithm.

For the same photo/preset/one-core work window of 300 decoded frames:

| Stage | Instructions | Cycles | Branch misses |
|---|---:|---:|---:|
| Before | 49,660,527,236 | 16,754,651,842 | 182,651,439 |
| Attuned deadzone | 44,372,650,340 | 13,448,870,508 | 82,743,264 |

The four-cell pilot decoder before/after ratios are 1.223/1.042 for LowLatency
and 1.504/1.228 for LowCpu on one/four cores. Corresponding C decoder controls
moved 1.272/0.965 and 1.127/0.995. Encoder arm latency also moves substantially
between these builds despite no encoder source change; these pilot timing
ratios therefore do not establish the isolated effect of this kernel.
Counter work windows and full C pixel checks support the narrower attribution.
Raw artifacts use `dequant-before`, `dequant-after`, `pilot-dequant-simd-1` and
`compare-dequant-simd-1.json` in the same optimization archive.

```text
run-heavy: done rc=0 24s | peak-RSS 0.40GiB | min-avail 26442MiB | peak-load 0.67
run-heavy: done rc=0 4s | peak-RSS 0.03GiB | min-avail 48044MiB | peak-load 0.46
run-heavy: done rc=0 3s | peak-RSS 0.03GiB | min-avail 48057MiB | peak-load 0.34
run-heavy: done rc=0 22s | peak-RSS 0.18GiB | min-avail 47889MiB | peak-load 0.74
```

## Direct coefficient writes and forward deadzone quantization

LowLatency DWT writes into the precinct's contiguous component region directly.
It clears the same coefficient extent and computes the same GCLI/significance
rows, while removing the worker's coefficient staging buffer and its copy.
LowCpu still copies from its component-major frame into precinct storage.
The 1,728/1,728 profile gate, including changed/repeated frames, passes.

Forward deadzone quantization now uses a separate attune/magetypes sixteen-lane
family. It preserves group truncation, zero/sign handling and the scalar tail.
The uniform path is unchanged. Direct C controls exercise GTLI 0–15 and lengths
0–257 across available dispatch permutations, including signed zero and full
coefficient bit patterns. The 1,404/1,404 frame gate and workspace tests pass.

Protocol version 7 measures one Rust reusable-output encoder session in place
of its owned-output arm; it retains both C controls and both decoders. This
matches the original protocol's number of Rust sessions. Version 6 deliberately
keeps both Rust ownership arms and remains auditable. The large encoder timing
movements between decoder-only builds motivate this additional control; their
cause is not established. Cross-protocol comparisons are now rejected by the
comparison tool. Four version-7 cells pass exact arm/round/hash validation.

For 300 reused-output encode calls on the usual photo/preset/one-core control,
the forward-quantizer change measures:

| Stage | Instructions | Cycles | Branch misses |
|---|---:|---:|---:|
| Direct coefficient writes, scalar quantizer | 62,112,023,895 | 15,881,403,599 | 95,153,370 |
| Attuned deadzone quantizer | 52,955,666,458 | 13,819,274,770 | 69,191,627 |

One before/after version-7 pilot gives reused-encoder ratios 1.161/1.130 for
LowLatency and 1.216/1.153 for LowCpu on one/four cores. C reuse controls move
1.007/1.008 and 0.723/0.979 respectively; the LowCpu one-core C movement is large.
These remain exploratory pilots. Artifacts are `pilot-single-session-1`,
`pilot-quant-simd-1`, `compare-quant-simd-1.json` and the `stat-quant-{before,after}`
records. Product source stages are 77102ced and 0c53f09c; protocol source is
dce57439. Source code and actual ELF hashes remain separate provenance fields.

```text
run-heavy: done rc=0 25s | peak-RSS 0.41GiB | min-avail 26030MiB | peak-load 0.93
run-heavy: done rc=0 23s | peak-RSS 0.41GiB | min-avail 26271MiB | peak-load 1.04
run-heavy: done rc=0 20s | peak-RSS 0.17GiB | min-avail 47852MiB | peak-load 0.45
run-heavy: done rc=0 20s | peak-RSS 0.17GiB | min-avail 47880MiB | peak-load 0.83
run-heavy: done rc=0 4s | peak-RSS 0.03GiB | min-avail 48068MiB | peak-load 0.55
run-heavy: done rc=0 3s | peak-RSS 0.03GiB | min-avail 48068MiB | peak-load 0.34
```

## Word-at-a-time coefficient decoding

The decoder reads each group's bounded bitplanes from one big-endian word and
gathers the four coefficients with portable bit operations. A short-window
fallback preserves zero padding exactly. Oversized corrupt GCLIs retain the
scalar C reader's fifteen-plane cap while debiting the original declared budget.
The path uses attune dispatch; no unsafe code enters the product.

New direct scalar-C controls cover GTLI 0–15, widths 0–65, embedded/separate
signs, both nibble alignments, valid/arbitrary GCLI bytes, and sufficient/failing
budgets across available dispatch permutations. They compare acceptance, reader
position and remaining budget; successful calls also compare all coefficients
and leftover signs. Separate boundary tests compare short-window word reads
with the existing zero-padded nibble reader. Workspace tests and the unchanged
1,404/1,404 frame gate pass.

The usual 300-frame one-core LowLatency decoder work windows measure:

| Stage | Instructions | Cycles | Branch misses |
|---|---:|---:|---:|
| Nibble loop | 44,372,650,460 | 13,929,242,509 | 82,741,115 |
| Plane words | 41,846,242,069 | 12,187,709,779 | 42,585,092 |

The single-launch version-7 pilot decoder before/after ratios are 1.212/1.047
for LowLatency and 1.170/1.134 for LowCpu on one/four cores. C controls move
1.260/1.048 and 1.054/1.029 respectively. Artifacts are `pilot-unpack-words-1`,
`compare-unpack-words-1.json` and the `stat-unpack-{before,after}` records.
Source stage: 01dc3c0b. These remain pilot/counter evidence; native ARM/WASI,
emulated AVX-512 and representative timing/allocation refreshes are outstanding.

```text
run-heavy: done rc=0 25s | peak-RSS 0.41GiB | min-avail 26125MiB | peak-load 0.59
run-heavy: done rc=0 20s | peak-RSS 0.17GiB | min-avail 47900MiB | peak-load 0.35
run-heavy: done rc=0 3s | peak-RSS 0.03GiB | min-avail 48023MiB | peak-load 0.26
run-heavy: done rc=0 3s | peak-RSS 0.03GiB | min-avail 48075MiB | peak-load 0.20
```

## Bounded precinct storage and tier-specific transposes

Per-precinct rate modes now follow C's interleaved DWT → rate control → packing
flow. Each worker retains one precinct, or two when vertical prediction needs
the preceding precinct. Per-slice common-quantization modes still retain the
slice needed by their search. Geometry-sized precinct vectors reserve once.
LowLatency already writes coefficients directly into those buffers; LowCpu
continues to use its component-major frame. Budget distribution, padding moves,
cache tags and packet construction retain their existing C contracts.

The 1,728/1,728 profile gate passes. Twenty-six additional single-slice controls
use 128×1025 inputs and changed/repeated/error recovery, including both profiles,
8/12-bit input, both per-precinct modes, all predictors, fast/full signs,
deadzone/uniform quantization, packetization and selected lossless cases.
The 816/816 lossless gate also passes.

Heaptrack controls use 128×4096 RGB8, one 4096-row slice, 8 bpp,
LowLatency/RCT, no prediction, one pinned core. Both binaries use the same
expanded control and independently C-check both changing input patterns:

| Stage | Whole-process calls, 1 / 10 loop frames | Peak tracked heap |
|---|---:|---:|
| Retained whole slice | 3,844 / 3,844 | 133.30 MB |
| Bounded precinct storage | 764 / 764 | 79.04 MB |

Totals include libtest, both generated inputs and two C oracle encodes. The
remaining peak is not claimed as codec-only memory. Profiler-inclusive RSS did
not show a corresponding reduction; the tracked-heap and allocation figures
are reported separately. Both stages already add zero allocation calls for
nine further frames. Artifacts: `ring-{before,after}-tall-p0-vp0-n{1,10}`.
The ordinary photo pilot encoder before/after ratios are 1.004/1.007 and
1.014/0.997 across the two presets and core budgets: it establishes no material
latency win for the default small slice.

BMI2 helpers use attune's tier-generated architecture guards; no manual
`cfg(target_arch)` is required. Native workspace/clippy/1,404-cell gates pass,
as do no_std clippy and target checks for AArch64, ARMv7, i686 and both WASM
targets. The sparse helpers generate only the direct bodies used from feature
contexts. Both new quantizer families, grouped reader and C boundary controls
remain active across available dispatch permutations. Full native ARM/WASI
and AVX-512-emulation refreshes remain outstanding.

The BMI2 stage's one-core 300-frame encode window records 50,901,785,132
instructions and 13,676,542,316 cycles; decoder records 41,483,358,488
instructions and 12,271,652,924 cycles. Against the preceding portable-transpose
stage these are small changes; the decoder cycle count increases slightly.
The four photo cells give no consistent wall-clock advantage. The records are
retained under `stat-bmi2` and `pilot-bmi2-1`, without a broad speed claim.

Successful `encode_into` calls now retain initialized byte length until the
writer replaces the data, avoiding a full zero fill from clear-then-resize.
Every error path still clears both public lengths. Dirty prefilled output,
changed/repeated content, 1,154 configuration controls, the new large-slice
controls and 1,404/1,404 frame cells pass with the shared implementation.

```text
run-heavy: done rc=0 26s | peak-RSS 0.42GiB | min-avail 26033MiB | peak-load 1.31
run-heavy: done rc=0 2s | peak-RSS 0.19GiB | min-avail 26968MiB | peak-load 1.00
run-heavy: done rc=0 23s | peak-RSS 0.41GiB | min-avail 26005MiB | peak-load 0.45
run-heavy: done rc=0 8s | peak-RSS 0.22GiB | min-avail 26523MiB | peak-load 0.22
run-heavy: done rc=0 25s | peak-RSS 0.40GiB | min-avail 26218MiB | peak-load 0.76
run-heavy: done rc=0 0s | peak-RSS 0.10GiB | min-avail 48067MiB | peak-load 0.39
run-heavy: done rc=0 0s | peak-RSS 0.10GiB | min-avail 48099MiB | peak-load 0.20
run-heavy: done rc=0 1s | peak-RSS 0.10GiB | min-avail 48077MiB | peak-load 0.17
run-heavy: done rc=0 1s | peak-RSS 0.10GiB | min-avail 47999MiB | peak-load 0.17
run-heavy: done rc=0 25s | peak-RSS 0.17GiB | min-avail 47895MiB | peak-load 0.61
```


## Decoder row ownership (2026-11-07)

RCT reconstruction previously used one reconstruction context even when entropy
unpacking used four workers. Reconstruction now partitions contiguous slice
ranges and all their output planes over the retained pool, with no job vector.
The split follows the actual emitted rows: V1 delays one row and V2 delays three.
Each job retains separate in-slice and boundary-recalculation buffers; global
IDWT indices and C's non-synchronized overlap order remain intact. Independent
components reconstruct in separate jobs.
Whole-frame colour transforms retain their existing serial reconstruction.

The new regression checks 864 depth/proxy/MSB/slice configurations against C,
including changed/repeated frames and strided planes without final-row padding.
All six native identity suites, the 200-stream special gate and the three bounded
corruption suites pass unchanged. Native validation: 43 seconds, peak RSS
0.32 GiB, minimum available 24,065 MiB, peak load 4.20 (`run-heavy`, 12 GiB cap,
four build jobs). Log on i270:
`~/tmp/zenjpegxs-parallel-native-gates-20261107.log`.
Latency, allocation and ARM/runtime refresh for this change are separate gates.


Two before/after photo-pilot launches measured RCT/four-core decoder medians
1.397× faster, with C decode controls moving 1.061×. Independent RGB/four-core
was 0.885× its previous speed (C control 1.011×). The worker policy therefore
uses slice reconstruction for RCT and retains component jobs for independent
RGB. These are four-cell pilots, not representative speed claims. Artifacts:
`pilot-parallel-before-repeat`, `pilot-parallel-rows-{1,2}` and
`comparison-parallel-rows-repeated.json`. Both candidate runs passed all C
byte/pixel checks. Run-heavy: 24/21/20 seconds, peak RSS 0.17 GiB per run.
The measured ELF annotation (`asm-idwt-before-full-symbol.txt`) also exposes
repeated per-lane bounds tests in the horizontal IDWT block loads. The earlier
annotation attempt with the wrapper name selected no samples and is preserved
as a failed observation, not kernel evidence.


## Checked horizontal-IDWT blocks (2026-11-07)

The eight-lane horizontal inverse-wavelet loop now takes checked fixed arrays
for each signed 16-bit input block and a checked contiguous 32-bit low block.
The lifting order, wraparound arithmetic, edge formulas and tails are unchanged.
The measured ELF annotation confirms packed sign extension (`vpmovsxwd`) in
place of repeated guarded lane loads. The one-core photo/300-frame decoder
window records 31,924,240,216 instructions and 10,044,938,968 cycles, versus
the previous decoder's 41,483,358,488 and 12,271,652,924. Branch misses are
42,487,164. This counter run passes first/final C pixel checks: 2 seconds,
peak RSS 0.03 GiB, minimum available 48,024 MiB, peak load 0.31.

The photo pilot's decoder median before/after ratios are 1.150/1.700 for
LowLatency on one/four cores, and 1.622/1.163 for LowCpu. C decoder controls
move 1.100/1.106 and 1.210/1.003, respectively. This comparison includes the
RCT slice-worker change and retains component workers for independent RGB;
it is not an isolated kernel latency claim. The pilot is 21 seconds, peak RSS
0.17 GiB, minimum available 47,841 MiB, peak load 0.44. Artifacts:
`stat-idwt-blocks`, `pilot-idwt-blocks-1`, `comparison-idwt-blocks-1.json`,
`cpu-idwt-blocks`, and `asm-idwt-blocks.txt` in the optimization archive.

All six native identity suites, all three corruption gates, workspace tests,
the 200-stream special gate, existing per-tier C kernel controls and the 864
new row-boundary configurations pass. Native validation is 43 seconds, peak
RSS 0.31 GiB, minimum available 25,627 MiB, peak load 1.63. Source snapshot:
`2ece0da5af2faf4ecaac4e038e63815b1f4b659b`; binary SHA-256:
`b31b6b20ce10f2c35dddd3c9b3fe621479b500ff80abffcc01644ff359a5884a`.


## Current runtime and allocation refresh

At codec source 4059947b, WASI scalar and SIMD128 each pass 38/38 existing C
fixtures. Sapphire Rapids emulation passes all 16 kernel dispatch permutations,
1,488/1,488 matrix cells (192 agreeing rejections) and 1,404/1,404 entropy/rate
cells (36 agreeing rejections). Emulated execution is not a native AVX-512
hardware measurement. Logs on i270:
`~/tmp/zenjpegxs-optimized-runtime-20261107/`; binary hashes are recorded there.
The frame identity binary is unchanged through the emulated suites.

The current four-photo-cell allocation pilot passes all 16 one/ten-frame pairs
across Rust/C reusable encode/decode: zero additional calls for nine extra
frames, with independent C bytes/pixels. It preserves 32 Heaptrack traces and
Massif snapshots under `allocation-pilot-idwt-blocks/`. Maximum snapshot heap
includes setup; it is not codec-only constructor memory. Full 468-cell coverage
remains a separate gate.

Resource trailers, in order: WASI scalar, WASI SIMD128, emulated unit gate,
emulated matrix, emulated entropy/rate, current allocation pilot:

```text
run-heavy: done rc=0 1s | peak-RSS 0.06GiB | min-avail 26813MiB | peak-load 1.12
run-heavy: done rc=0 1s | peak-RSS 0.06GiB | min-avail 26777MiB | peak-load 1.36
run-heavy: done rc=0 28s | peak-RSS 0.41GiB | min-avail 26462MiB | peak-load 2.73
run-heavy: done rc=0 109s | peak-RSS 0.23GiB | min-avail 25225MiB | peak-load 3.77
run-heavy: done rc=0 147s | peak-RSS 0.23GiB | min-avail 25313MiB | peak-load 3.33
run-heavy: done rc=0 28s | peak-RSS 0.10GiB | min-avail 47684MiB | peak-load 1.12
```

The serial current profile refresh (`final-profile/`) also completes all 16
C/Rust recordings with C parity. It records user cycles/instructions/branches,
AMD queue-pressure counters, CPU stacks and PID-filtered IBS memory samples.
Every hardware counter reports 100% runtime. Resource trailer:

```text
run-heavy: done rc=0 91s | peak-RSS 0.14GiB | min-avail 43697MiB | peak-load 1.47
```


Native ARM refresh at source 108a713a (codec unchanged from 4059947b) passes
all six identity suites, all three bounded corruption gates, the 200 special
streams and the new 864 row-boundary configurations. All 686 copied C-reference
blobs match the pinned tree. Rust 1.97.1 / GCC 13.3.0; successful resource trailer:

```text
run-heavy: done rc=0 252s | peak-RSS 0.70GiB | min-avail 26985MiB | peak-load 9.03
```

Artifacts are preserved on zen-arm-xl and i270 under
`~/tmp/zenjpegxs-idwt-validation-20261107/`, including binary/source/log hashes.
The first attempt stopped before tests because the C reference was copied to a
nested directory; its log is retained. The corrected path used unchanged gates.
Temporary ARM Cargo output was removed after preserving all three executables.

Heaptrack summary rendering now omits formatted allocator stack listings while
retaining the original traces and Massif output. An eight-report Rust/C control
confirms identical allocation counts, printed heap peaks and maximum snapshot
heap values. This changes report formatting, not measured calls or frame gates.


## Complete retained-worker initialization and teardown

The first full allocation sweep stopped strictly after 61/468 configurations.
At `6801-168x256-b2-p0-t4`, Rust decode recorded 237 calls for one loop frame
and 240 for ten. The Heaptrack difference identifies lazy Crossbeam epoch/TLS
registration on a worker's first steal, plus collector/TLS cleanup. The raw
failed case and both reports remain under `allocation-full-idwt-blocks/`.
No comparison or allocation expectation was relaxed.

The retained pool now broadcasts scheduler initialization before a frame can
return, keeps fallibly reserved thread handles, and joins all workers after
signalling pool shutdown. Replacement also waits for the old pool. A TLS-drop
regression verifies two replaced and four final workers complete before return;
public Send/Sync/unwind contracts and error recovery still pass.

Five independent repeats of the failing configuration record 234/234 Rust
decoder calls, with all 20 Rust/C encode/decode pairs adding zero calls for nine
extra frames. Each repeats the independent C byte/pixel checks. These controls
use the combined direct-coefficient candidate, source snapshot 8c484bfc.
Source labels in root host/summary metadata were corrected from a temporary
candidate label to its verified full SHA; originals are retained separately.
The CLI now requires an exact source SHA and supports an explicit one-case
regression selection; the ordinary full gate still requires all 468 cells.
Full revalidation remains required before claiming allocation parity broadly.
Artifacts: `allocation-worker-regression-r{0,1,2,3,4}/`; each completed in
3/3/3/4/3 seconds, peak RSS 0.10 GiB per run.


## Direct decoder coefficient rows

As in C's slice unpacker, entropy decoding and inverse quantization now borrow
strided band rows directly from the disjoint frame coefficient arena. Worker
precinct rings retain only GCLI/significance metadata. Their coefficient slab
and the band-by-band frame copy are removed. Bounds-checked views preserve
column offsets, global band strides, partial final rows and malformed-input
errors without allocating job or view vectors.

The combined direct-row/worker-lifecycle candidate passes every native identity
and corruption gate, the 200 special streams, 864 row-boundary controls and the
worker TLS teardown test. Native gate trailer:

```text
run-heavy: done rc=0 43s | peak-RSS 0.34GiB | min-avail 25385MiB | peak-load 1.47
```

The one-core photo/300-frame decoder window records 31,149,671,650 instructions
and 9,735,217,344 cycles, with 42,557,713 branch misses and C pixel parity.
This is a counter observation; the four-cell pilot has mixed latency movement
and its C controls also move. No universal speedup is inferred. Artifacts:
`stat-direct-decode`, `pilot-direct-decode-1`, `comparison-direct-decode-1.json`.
The stat run is 2 seconds, peak RSS 0.03 GiB; pilot is 20 seconds, peak RSS
0.17 GiB. Binary SHA-256:
`f71e36fb3cfbea90bb9d93cee71bb1cbf071ef0cdc0309de78d484bc2d7d02db`;
source snapshot `8c484bfc9d30188269d82684e57f65a6dad2c21c`.


## Matched-ownership memory-operation and cache counters

Seven parity-gated windows measure 300 frames each on photo 1003, 1024×768,
4 bpp, LowLatency + RCT, CPU 2. Rust before/after encoding keeps the same owned
output contract; the additional reusable-output arm isolates that ownership
choice. Before is d5b9d7b8; after is snapshot 8c484bfc (landed codec 89a2227d).
All five grouped hardware events report 100% runtime without multiplexing.

| Arm | Load dispatches | Store dispatches | Load/store dispatches | L2 data misses |
|---|---:|---:|---:|---:|
| Rust encode, before, owned | 16,800,079,169 | 4,582,496,468 | 790,251,568 | 70,565,346 |
| Rust encode, after, owned | 7,615,031,353 | 3,007,326,957 | 245,228,900 | 15,024,359 |
| Rust encode, after, reused | 7,620,171,215 | 3,006,626,958 | 245,648,096 | 12,323,011 |
| C encode, current, reused | 4,414,062,228 | 2,545,907,305 | 82,380,457 | 12,317,900 |
| Rust decode, before | 9,109,217,908 | 2,956,354,497 | 63,442,748 | 24,066,906 |
| Rust decode, after | 5,983,000,231 | 2,741,671,568 | 5,127,584 | 20,353,042 |
| C decode, current | 2,318,843,912 | 1,445,150,827 | 10,759,121 | 25,700,550 |

Matched owned encoding reduces load dispatches 54.7%, store dispatches 34.4%
and L2 data misses 78.7%. Decoder load dispatches fall 34.3% and L2 data misses
15.4%. The current reused encoder and C have similar L2 miss counts here;
Rust decode has fewer, despite executing more instructions and load dispatches.
These are hardware operation/request counts, not bytes, bandwidth or latency
percentages. Dispatches can include speculative operations. The L2 event counts
L1 data misses that miss L2; it does not count every memory access or prefetch.
This single input does not establish representative wall-clock speed.

Events are `ls_dispatch.ld_dispatch`, `ls_dispatch.store_dispatch`,
`ls_dispatch.ld_st_dispatch`, `l2_cache_misses_from_dc_misses`, plus user cycles.
`perf list --details` verified their Zen 3 definitions. Artifacts and derived
summary: `locality-direct-decode/`. Resource trailer:

```text
run-heavy: done rc=0 19s | peak-RSS 0.03GiB | min-avail 48007MiB | peak-load 0.38
```

The direct-row/worker-lifecycle source also passes all six native ARM suites,
all three corruption gates, special streams, row-boundary and worker-TLS tests.
Its copied reference again passes 686/686 blob checks. Source 040ae06a, codec
89a2227d; logs/binaries/source hashes are preserved under
`~/tmp/zenjpegxs-direct-validation-20261107/` on i270 and zen-arm-xl.
Temporary ARM Cargo output and its lock were removed after preserving evidence.

```text
run-heavy: done rc=0 269s | peak-RSS 0.72GiB | min-avail 26876MiB | peak-load 9.76
```


The current direct-row/worker source also passes Rust 1.89 std and no_std
library checks with the `avx512` feature enabled; the declared minimum compiler
remains supported. Both WASI modes pass 38/38, the emulated 14-test unit gate
passes all dispatch permutations, and unchanged emulated matrix/knob gates
pass 1,488/1,488 and 1,404/1,404 valid cells, with all 192/36 rejections agreeing.
Logs: i270 `~/tmp/zenjpegxs-direct-runtime-20261107/` and
`~/tmp/zenjpegxs-direct-msrv-20261107.log`. Resource trailers for MSRV, emulated
unit, matrix and knobs respectively:

```text
run-heavy: done rc=0 6s | peak-RSS 0.36GiB | min-avail 26728MiB | peak-load 0.65
run-heavy: done rc=0 26s | peak-RSS 0.41GiB | min-avail 26478MiB | peak-load 1.34
run-heavy: done rc=0 101s | peak-RSS 0.23GiB | min-avail 26502MiB | peak-load 2.10
run-heavy: done rc=0 137s | peak-RSS 0.23GiB | min-avail 26493MiB | peak-load 2.06
```


The first current profiler refresh stopped before its first recording because
a FIFO scratch name reused the case basename from an older output directory.
`profile-performance.py` now scopes those control paths by the resolved output
case path's SHA-256. Original controls and the failed attempt remain intact;
fresh recordings use `direct-final-profile-v2/`. No counter, frame count, parity
check or timing window changed. Existing recordings remain immutable.


## Full reusable allocation grid

The current direct-coefficient/complete-worker-lifecycle binary passes the full
468/468 frozen real-image configurations: all 1,872 one/ten-frame Rust/C
reusable encode/decode pairs add zero calls for nine additional frames.
There are 3,744 retained Heaptrack recordings, independent C encoder-byte and
decoder-pixel checks, input hashes and per-cell result/trace checksums.
Raw data: `allocation-full-direct-decode/`; derived allocation/printed-heap
values are in `cells.tsv`. Source snapshot 8c484bfc, codec 89a2227d, ELF f71e36fb.
This is the existing RGB8 grid, two presets, one/four physical cores. It does
not claim the original owned-return API has zero ownership allocations.
Whole-process counts/heap peaks include setup, buffers, warmup and validation.

```text
run-heavy: done rc=0 1810s | peak-RSS 0.27GiB | min-avail 47179MiB | peak-load 2.20
```

All 56 landed or explicitly named source snapshots have been exported with
checksums. The earlier array/iterator prototypes retain candidate source
references; they are not presented as exact source-to-ELF mappings. Current
measured ELF/source snapshots, ARM binaries/provenance and WASI/SDE binaries
are copied into the canonical archive. Historical partial/failed runs remain
separate from completed results.

## Final representative timing and memory scope

The [optimized comparison](performance_2026-11-07.md) uses the unchanged 468-cell
plan with protocol 7, source 8c484bfc and ELF f71e36fb. All 30 rounds per arm,
936 result/stream hashes, 234 cross-core byte pairs, 47 prepared inputs and
12 PNG sources pass. Mean-based geometric Rust/C time ratios are:

| Physical cores | Encode | Decode |
|---|---:|---:|
| 1 | 1.057 | 1.463 |
| 4 | 0.697 | 1.463 |
| All configurations | 0.859 | 1.463 |

These are equal-weight configuration ratios for this fixed RGB8 subset. The
large/native bucket still takes 1.622 times C's one-core encoding time and
1.871/1.655 times its one/four-core decoding time. Four-core large-image
encoding takes 0.841 times C. There is no claim of universal speed superiority.
Median sensitivity and a four-cell same-binary repeat are in the report;
the repeat's decoder times vary appreciably without a code change.

```text
run-heavy: done rc=0 3436s | peak-RSS 0.92GiB | min-avail 47626MiB | peak-load 3.05
run-heavy: done rc=0 20s | peak-RSS 0.17GiB | min-avail 48446MiB | peak-load 1.42
run-heavy: done rc=0 11s | peak-RSS 0.06GiB | min-avail 48568MiB | peak-load 1.12
```

Current Heaptrack whole-process peak heap for photo 1003, 1024×768, 4 bpp:

| Preset | Cores | Rust encode_into | C encode | Rust decode | C decode |
|---|---:|---:|---:|---:|---:|
| LowLatency + RCT | 1 | 5.99M | 5.93M | 17.40M | 27.25M |
| LowLatency + RCT | 4 | 7.23M | 6.26M | 18.68M | 27.46M |
| LowCpu, independent RGB | 1 | 10.56M | 52.92M | 17.38M | 26.82M |
| LowCpu, independent RGB | 4 | 10.83M | 52.92M | 18.21M | 27.01M |

Values retain Heaptrack's printed units/rounding and agree between the one- and
ten-loop-frame processes. They include input, setup, warmup and validation;
they are neither isolated constructor memory nor codec-only peaks. LowLatency
encoding uses more whole-process heap than C here. Massif snapshot maxima are
kept separately and are not substituted for actual peak heap.

Current direct-row Coz recordings retain 79 encoder and 68 decoder experiments,
with parity-gated 5,000-frame windows. Their binary is cc5dea7d, source 9ffe1d20,
separate from the native timing executable. These recordings support hotspot
investigation; a single recording does not establish a causal speedup. The
16/16 final CPU/stall/IBS windows live in `direct-final-profile-v2/`.
