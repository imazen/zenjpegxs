# Current C / Rust comparison — 2026-11-07

Complete: **468/468 configurations**, 30 rounds per arm, zero global unreliable
or incomplete results. Every case passes C encoder-byte and decoder-pixel parity.

**Ratios are Rust time / C time; below one means Rust is faster.** Each is the
geometric mean of matched per-configuration ratios, with equal weight per cell.
Mean and median columns use the corresponding arm statistic. These describe
this fixed RGB8 selection, without population confidence intervals.

| Physical cores | Cases | Encode, mean | Decode, mean | Encode, median | Decode, median |
|---|---:|---:|---:|---:|---:|
| 1 | 234 | 1.075× | 1.033× | 1.164× | 0.990× |
| 4 | 234 | 0.703× | 1.124× | 0.644× | 1.112× |

Across all 468 cells: encode **0.870×**, decode **1.078×** C time.
The median-based whole-set ratios are 0.866× encode and 1.049× decode.
Rust decode is close to C in the one-core aggregate; native-size decoding still
favors C on both core budgets. Four-core encoding takes less time in aggregate,
while one-core large-image encoding still favors C.

| Long-edge bucket | Cores | Cases | Encode | Decode |
|---|---:|---:|---:|---:|
| 64 | 1 | 24 | 0.605× | 0.758× |
| 64 | 4 | 24 | 0.497× | 1.197× |
| 256 | 1 | 72 | 0.722× | 0.976× |
| 256 | 4 | 72 | 0.606× | 1.023× |
| 1024 | 1 | 72 | 1.307× | 1.000× |
| 1024 | 4 | 72 | 0.768× | 1.096× |
| Native, capped at 4096 | 1 | 66 | 1.652× | 1.276× |
| Native, capped at 4096 | 4 | 66 | 0.853× | 1.251× |

Raw Rust mean-time wins: encode 290/468, decode 152/468.
C wins all 132 native-size decoder cells. Counts are descriptive, not significance
tests. The raw table also retains content-class, rate and preset groupings.

## Four-thread pixel rate and size definitions

Pixel rate is calculated from each measured mean frame-call time as
`width × height × 1000 / time_ns` MP/s. The table is the geometric mean of
those per-case rates, with equal weight per configuration, matching the ratio
aggregation above. These are RGB pixels, not individual component samples.
Rust uses four worker threads within the four-physical-core budget on Ryzen
5900XT. This remains synchronous frame-call speed, not pipelined throughput.

| Input bucket | Cases | Rust encode MP/s | Rust decode MP/s |
|---|---:|---:|---:|
| 64-pixel long edge | 24 | 52.6 | 52.1 |
| 256-pixel long edge | 72 | 154.4 | 214.1 |
| 1024-pixel long edge | 72 | 253.6 | 379.3 |
| Original size, capped at 4096 | 66 | 311.8 | 383.9 |
| All four-thread cases | 234 | 196.4 | 260.4 |

“Native-size” is the earlier table's shorthand for the largest preparation
bucket: keep the source resolution when its long edge is at most 4096; otherwise
resize proportionally to a 4096-pixel long edge. Dimensions are rounded to even
numbers, no input is upscaled, and duplicate geometries are omitted. It does not
mean every frame is 4096 pixels wide or that all sources remain unresized.

This bucket has 11 distinct inputs, from 1920×1080 to 3134×4096 (2.074–12.837
megapixels). Other examples are 4000×3000, 3024×4032 and 2560×1440. The twelfth
source's largest geometry already appeared in an earlier bucket, so it is not
counted twice. Each of the 11 inputs has three rates and two presets, producing
66 configurations per core budget. The low whole-grid MP/s includes tiny-frame
overhead; it does not describe large-frame speed alone.

| Preset | Cores | Cases | Encode | Decode |
|---|---:|---:|---:|---:|
| LowLatency + RCT | 1 | 117 | 1.023× | 1.029× |
| LowLatency + RCT | 4 | 117 | 0.889× | 1.149× |
| LowCpu, independent RGB | 1 | 117 | 1.130× | 1.038× |
| LowCpu, independent RGB | 4 | 117 | 0.557× | 1.099× |

The [selection](representative-selection.tsv) contains 12 imazen-26 PNG-v3
sources: three each from photos, screens, line/document and mixed content. It
produces 47 opaque RGB8 sizes without upscaling. Rates are 2/4/8 bpp; the tiny
bucket uses 8 only. Presets differ in color transform as well as CPU profile:
C rejects LowCpu with RCT. See the [protocol](README.md) for all fixed settings.

Both encoders reuse caller-owned output; Rust uses `Encoder::encode_into`.
Both decoders reuse their planes. C owned-output encoding remains a separate
control and is excluded from the headline ratios. Sessions persist across each
configuration. File I/O, layout conversion, construction, warmup and parity
verification are outside timed calls. zenbench interleaves arms for 30 rounds.
The measurement is synchronous frame-call latency, not multi-frame throughput.

Measurements use Ryzen 9 5900XT, CPU 2 or distinct physical CPUs 2–5, runtime
dispatch and no `target-cpu=native`. CPU frequency is uncontrolled. Coverage
here excludes other CPUs, higher depths, subsampled YCbCr and other coding modes.

## Same-binary repeat controls

The four-cell photo control runs before and after the full grid, using the
same executable, protocol and stream bytes. Both pass all checks. The table
reports the minimum/maximum after/before median time ratios across those four
cells. It measures movement without attributing it to code changes.

| Arm | Minimum after/before | Maximum after/before |
|---|---:|---:|
| encode/Rust/reuse-output | 0.833× | 1.014× |
| encode/C/reuse-output | 0.971× | 1.036× |
| decode/Rust/reuse-output | 0.994× | 1.174× |
| decode/C/reuse-output | 0.957× | 1.126× |

Individual-arm variance remains despite clear global flags. The one-core decode
mean/median distinction and repeat-control movement limit precision; these are
descriptive ratios, not a statistical claim that a small difference is causal.
No comparison with the older codec is inferred from this run.

## Source, audit and evidence

Codec commit `bebb7e3cb6e1d498dbf84883533ca72a437d81eb`; executable SHA-256:
`1efeeb2f8125bc7901dd18951640e67b9472bc072c521c7f3722e28513ec1552`.
Both C and Rust live in that exact preserved executable. The C base is
`01bc7cc7123d2e4a3e330632fabec873f3cee62b` with the two explicit
[Sd-row corrections](../reference/patches/README.md). Rust is 1.99.1 / LLVM
23.1.1, release thin LTO, one codegen unit, line tables, no Coz instrumentation.
C is GCC 15.2.0, CMake Release (`-O3 -DNDEBUG`), NATIVE=OFF and LTO=OFF.
The [inner-loop report](inner_loops_2026-11-07.md) preserves the original build
and C archive hashes. This measurement reuses that binary without rebuilding.

The completed audit verifies 936 result/stream checksums, 234 cross-core byte
identity pairs, all 47 prepared inputs and all 12 source PNGs. All five arms
have 30 rounds in every configuration. No case was retried or excluded.
Earlier partial summaries remain explicitly labeled `preview-through-small`
and `preview-through-1024`, separate from `final-analysis`.

The [previous full-grid report](performance_2026-11-07.md) measures the older
89a2227d codec; these results supersede it for current-codec C/Rust timing.
The allocation grid was not rerun here; the final-codec four-cell allocation
pilot is documented in the inner-loop report. No parameters or defaults were
fitted from these measurements.

Whole-run resources include both implementations and harness setup; they do
not measure memory separately per codec.

```text
run-heavy: done rc=0 3329s | peak-RSS 0.92GiB | min-avail 47545MiB | peak-load 2.63
```

Raw data is preserved at
`tower:/mnt/user/coefficient/output/zenjpegxs/current-vs-c-2026-11-07/`
(NFS view `/mnt/tower/output/zenjpegxs/current-vs-c-2026-11-07/`). The archive
contains `full/`, `control-before/`, `control-after/`, all analyses, the exact
binary/source archive, build metadata, commands, logs and measurement tools.
Frozen input data remains in the sealed `performance-2026-11-06` sibling;
`full/host.json` records its path. The older result archives remain separate.

The seal covers 2,420 files / 771,593,714 bytes. `SHA256SUMS` has SHA-256
`7ccee97b4d15b9bd10616e1abf631249ab44e1de126002104e84d748be995d9e`.
`ARCHIVE.json` records completed 468/4/4 measurement gates and names the
self-referential metadata excluded from that manifest.
Every archived file was rehashed successfully, including the executable and its
embedded source revision. The copied run also passes the full 936-artifact,
234-cross-core-pair and 47-input/12-source audit without modifying the seal.
