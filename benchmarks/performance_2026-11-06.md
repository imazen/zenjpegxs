# Real-image C / Rust comparison — 2026-11-06

Status: complete; 468/468 configurations. Global unreliable flags: 0; incomplete results: 0.

Ratios below are **Rust elapsed time / C elapsed time**. Values above 1 mean Rust takes longer. Each ratio is the geometric mean of matched configuration ratios, computed from each arm’s mean time. These describe this fixed evaluation set; they are not confidence intervals for a wider image population. Some individual-arm timings have variance warnings (25–35% CV in the 1024×768, 4 bpp, LowLatency, one-core photo case). Clear global flags do not imply low variance. Median sensitivity is reported below.

| Long-edge bucket | Physical-core budget | Cases | Encode | Decode | Encode with C owned-output control |
|---|---:|---:|---:|---:|---:|
| 64 | 1 | 24 | 1.64× | 1.79× | 1.61× |
| 64 | 4 | 24 | 2.61× | 5.89× | 2.63× |
| 256 | 1 | 72 | 1.50× | 2.07× | 1.53× |
| 256 | 4 | 72 | 1.99× | 3.24× | 1.98× |
| 1024 | 1 | 72 | 3.06× | 2.82× | 3.06× |
| 1024 | 4 | 72 | 2.33× | 3.28× | 2.33× |
| Native, capped at 4096 | 1 | 66 | 3.81× | 3.38× | 3.78× |
| Native, capped at 4096 | 4 | 66 | 2.85× | 3.98× | 2.82× |

All completed cases passed encoder byte and decoder pixel parity before timing. C persistent-session encoding also matched the ordinary C oracle wrapper. Each timing arm warmed and verified its persistent session before measurement.

The selection contains 12 imazen-26 PNG-v3 images: three each from photos, screens, line/document, and mixed content. The [selection manifest](representative-selection.tsv) retains source URLs and hashes. Resizing produces 47 distinct opaque RGB8 inputs. Sizes are 64/256/1024/4096 long-edge buckets, capped at native dimensions, without upscaling. Two valid presets are used: LowLatency with RGB RCT, and LowCpu with independent RGB planes. Rates are 2/4/8 bpp; the tiny bucket uses 8 only. See the [protocol](README.md) for fixed coding settings and exclusions.

Measurements ran on Ryzen 9 5900XT (AVX2), using CPU 2 for the one-core budget and CPUs 2–5 for four cores. These are distinct physical cores. Both implementations occupy the same executable and use runtime dispatch. Neither build uses target-cpu=native. Rust uses release thin LTO; the C reference uses CMake Release with NATIVE=OFF and LTO=OFF. CPU frequency was not controlled or verified by the harness.

File I/O, layout conversion, construction and parity checks are outside timed calls. Sessions persist throughout each configuration. C uses a reusable output allocation; the additional C control allocates a fresh output each encoded frame, matching Rust’s output ownership. Both decoders reuse their output planes. Timing is synchronous frame-call latency, not maximum throughput from multiple in-flight frames. zenbench 0.1.11 interleaves arms for 30 rounds, with 100 ms warmup and a 5 ms minimum sample target.

| Preset | Cores | Cases | Encode | Decode |
|---|---:|---:|---:|---:|
| LowLatency + RCT | 1 | 117 | 2.04× | 2.48× |
| LowLatency + RCT | 4 | 117 | 2.08× | 3.80× |
| LowCpu, independent RGB | 1 | 117 | 2.94× | 2.68× |
| LowCpu, independent RGB | 4 | 117 | 2.72× | 3.53× |

The presets differ in color transform as well as CPU profile: C rejects LowCpu with RCT. This table does not isolate a CPU-profile effect. Coverage is RGB8; subsampled YCbCr, higher bit depths, other coding modes and other CPUs are not measured here.

Median sensitivity (whole-set geometric means of per-cell median ratios):

- 1 core(s): encode 2.73×; decode 2.97× (mean-based: 2.45× and 2.57×).
- 4 core(s): encode 2.26×; decode 3.70× (mean-based: 2.38× and 3.66×).

Raw mean-time wins for Rust: encode 11/468; decode 0/468. These are descriptive counts, not significance tests.

Source and binary identity:

- Rust codec source unchanged from `0034345234dfc9ce7d77aa38a882f3bf88854253`; benchmark build `dd971ea924db2d747b67b269b6709f0862ec89e9`; driver `8f3a44204bdae8f382c40fd0d9dc499531113ffa`.
- C `01bc7cc7123d2e4a3e330632fabec873f3cee62b` (SVT-JPEG-XS 0.10.0) with the two explicit [Sd-row patches](../reference/patches/README.md).
- Measured executable SHA256: `496e98a4a485ca70676055591690915c636b3aae172ae0c2758f746bd2ef3aa7`.
- Rust compiler: `rustc 1.99.1 (58cf8f9c3 2026-10-13)`; C compiler: `cc (Ubuntu 15.2.0-16ubuntu1) 15.2.0`.

Artifacts are on tower under `/mnt/user/coefficient/output/zenjpegxs/performance-2026-11-06/`: `full-v5/` contains the frozen plan, per-cell raw zenbench JSON, commands, logs, streams and hashes; `final-analysis/` contains the derived table; `build-v5.json` records build and dependency-lock hashes. Earlier pilots and the interrupted per-batch-session run remain separately labeled and are excluded from this report. No parameter, threshold or product default is fitted from these results.

Whole-run resource usage (both implementations share the process; this is not a per-implementation memory comparison):

```text
full-v5.log
run-heavy: done rc=1 4203s | peak-RSS 0.81GiB | min-avail 46881MiB | peak-load 5.29
full-v5-resume-v6.log
run-heavy: done rc=0 150s | peak-RSS 0.34GiB | min-avail 47544MiB | peak-load 2.08
```


Archive audit passed: 468 configurations, 936 result/stream checksums, 234 cross-core byte-identity pairs, 30 rounds per arm, 47 prepared RGB inputs and 12 source PNGs.


Measurement executable cohorts: performance-v5: 451 configurations, performance-v6: 17 configurations.

The initial measurement pass stopped during an untimed procfs affinity audit when a joined thread disappeared between directory enumeration and reading its status. No codec parity mismatch occurred. Completed configurations were retained only after checksum and round-count verification. The failed attempt is preserved under `full-v5/failed-attempts/`; the remaining configurations were measured with the same frozen plan, timed operations and sampling parameters after hardening that audit.
Resume harness/driver commit: `b5ff1d80bcadf84cd28954f52c2ee8815c4057a9`. Resumed executable SHA256: `9ea7ad30c4df30dc55712b336518bfec5da6cf2acf3829ce7092f04359695611`. Resource trailers above cover both measurement passes.


Input/data/archive manifest: `SHA256SUMS`, SHA256 `e9914a6b164c4219a2fe2e9380f36b20fee994f996fdbf55a30efc6a6762d229`. The manifest covers inputs, binaries, final-run artifacts, derived tables and root JSON/log metadata; reports are separate.
