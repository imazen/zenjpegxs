# Optimized real-image C / Rust comparison — 2026-11-07

Historical codec revision 89a2227d, before the decoder inner-loop changes.
See the [current 468-cell refresh](current_vs_c_2026-11-07.md) for the final decoder.

Complete: 468/468 configurations; every arm has 30 rounds. All C encoder bytes and decoder pixels agree.
Raw evidence is preserved in the [sealed archive](optimization_2026-11-07.pointer.md).
The [decoder assembly comparison](decode_assembly_2026-11-07.md) examines the
remaining unpacking, conversion and inverse-wavelet instruction differences.

**Times below are Rust / C. Below 1 means Rust is faster.** Ratios are geometric means of matched cell ratios, with equal weight per configuration. They describe this fixed subset, without population confidence intervals.

| Physical cores | Cases | Encode, mean | Decode, mean | Encode, median | Decode, median |
|---|---:|---:|---:|---:|---:|
| 1 | 234 | 1.057× | 1.463× | 1.157× | 1.524× |
| 4 | 234 | 0.697× | 1.463× | 0.638× | 1.487× |

Whole-set mean-based times: encode 0.859×, decode 1.463×. Raw Rust wins: encode 296/468 and decode 36/468; these counts are descriptive, not significance tests.

| Long-edge bucket | Cores | Cases | Encode | Decode |
|---|---:|---:|---:|---:|
| 64 | 1 | 24 | 0.587× | 0.752× |
| 64 | 4 | 24 | 0.484× | 1.183× |
| 256 | 1 | 72 | 0.708× | 1.310× |
| 256 | 4 | 72 | 0.605× | 1.264× |
| 1024 | 1 | 72 | 1.297× | 1.626× |
| 1024 | 4 | 72 | 0.764× | 1.625× |
| Native, capped at 4096 | 1 | 66 | 1.622× | 1.871× |
| Native, capped at 4096 | 4 | 66 | 0.841× | 1.655× |

| Preset | Cores | Cases | Encode | Decode |
|---|---:|---:|---:|---:|
| LowLatency + RCT | 1 | 117 | 1.003× | 1.472× |
| LowLatency + RCT | 4 | 117 | 0.876× | 1.474× |
| LowCpu, independent RGB | 1 | 117 | 1.115× | 1.453× |
| LowCpu, independent RGB | 4 | 117 | 0.555× | 1.453× |

The fixed selection contains 12 imazen-26 PNG-v3 sources, three each from photos, screens, line/document and mixed content, producing 47 opaque RGB8 sizes without upscaling. Rates are 2/4/8 bpp; the tiny bucket uses 8 only. The [selection](representative-selection.tsv) and [protocol](README.md) preserve inputs and settings. The presets also differ in colour transform: C rejects LowCpu + RCT, so this does not isolate CPU-profile cost.

Both encoders reuse caller-owned output buffers; Rust uses `Encoder::encode_into`. Both decoders reuse output planes. The original owned Rust API remains available but is outside this protocol. C also has an owned-output control retained in the raw data. File I/O, layout conversion, construction, warmup and parity verification are outside timed calls. This measures synchronous frame-call latency, not multiple in-flight frame throughput.

The separate [allocation sweep](optimization_2026-11-06.md#full-reusable-allocation-grid) passes all 468 configurations: 1,872 C/Rust one-versus-ten-frame pairs add zero calls for nine additional frames. This is steady-state reusable-output parity; it does not isolate constructor allocation or claim the owned API allocates nothing.

Measurements use Ryzen 9 5900XT, CPU 2 or distinct physical CPUs 2–5, with runtime dispatch. Neither build uses target-cpu=native. Rust uses release thin LTO; C uses CMake Release, NATIVE=OFF and LTO=OFF. CPU frequency was not controlled. Clear global reliability flags do not rule out individual-arm variance; median sensitivity and repeated controls must be read alongside mean ratios. Coverage here is RGB8 on this host; other formats, depths, modes and CPUs are outside the timing grid.

Codec commit `89a2227d37a34a674b33c01766e49efa211fa8d6`; build snapshot `8c484bfc9d30188269d82684e57f65a6dad2c21c`; executable SHA-256 `f71e36fb3cfbea90bb9d93cee71bb1cbf071ef0cdc0309de78d484bc2d7d02db`. C is pinned to `01bc7cc7123d2e4a3e330632fabec873f3cee62b` with the two explicit [Sd-row corrections](../reference/patches/README.md).

Rust: `rustc 1.99.1 (58cf8f9c3 2026-10-13)`. C: `cc (Ubuntu 15.2.0-16ubuntu1) 15.2.0`.

Audit passed 936 result/stream checksums, 234 cross-core byte-identity pairs, 47 prepared inputs and 12 source PNGs. Whole-run memory below includes both implementations and harness setup; it is not per-codec memory.

```text
run-heavy: done rc=0 3436s | peak-RSS 0.92GiB | min-avail 47626MiB | peak-load 3.05
```

Raw run: `/mnt/tower/output/zenjpegxs/optimization-2026-11-06/full-direct-v7`. Derived cell table: `/mnt/tower/output/zenjpegxs/optimization-2026-11-06/final-direct-analysis/cells.tsv`. Build record: `/mnt/tower/output/zenjpegxs/optimization-2026-11-06/build-direct.json`. No parameter or product default is fitted from these measurements.

A four-cell photo control repeats this same executable, settings and bytes before and after the full run. The table reports the range of after/before median times, without attributing movement to code changes. In particular, the decoder repeat shows appreciable timing variation despite clear global reliability flags.

| Same-binary arm | Minimum time ratio | Maximum time ratio |
|---|---:|---:|
| encode/Rust/reuse-output | 0.987× | 0.996× |
| encode/C/reuse-output | 0.988× | 1.179× |
| decode/Rust/reuse-output | 0.970× | 1.172× |
| decode/C/reuse-output | 0.909× | 1.030× |

Repeat-control details: `/mnt/tower/output/zenjpegxs/optimization-2026-11-06/comparison-direct-decode-null-1.json`.
