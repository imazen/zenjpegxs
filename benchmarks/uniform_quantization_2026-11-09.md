# Uniform quantization kernels

The AVX2 uniform paths now use 16-bit high multiplies for per-group shifts,
following SVT commits [a809b6a0](https://github.com/OpenVisualCloud/SVT-JPEG-XS/commit/a809b6a0a2f14839d9b63ad52f8ed7fed3c403bd)
and [2db52f07](https://github.com/OpenVisualCloud/SVT-JPEG-XS/commit/2db52f074153632c980217f0d49b309f2de9f9ca).
Dequantization interleaves two vectors and adds two shifted terms per step.
Scalar behavior remains the fallback for other CPU tiers, GTLI-zero forward
quantization and malformed GCLI values. The malformed path retains signed-GCLI
handling, wrapping, error results and partial writes. No public API changed.

## Measurement limits first

Only **7/32 paired stage comparisons** across the two hosts qualify: all 30
rounds in both before/after binaries must have zenbench's clean gate. Other
measurements remain in the receipts with a null speedup; they are provisional.
A second r5900xt attempt also had background-process flags and is retained outside
git. No gate threshold was raised and no dirty round was removed from a mean.

These are repeated warm RGB8 inputs: photo 1003 at 1024×768 and screen 8201 at
1920×1080, uniform 4 bpp, LowLatency/RCT, one/four physical cores. Two paired
launches reverse binary order. They do not establish changing-video latency,
10-bit YUV throughput, a full representative corpus or current-upstream C speed.
The C controls remain the pinned 0.10 oracle plus its documented correctness
patches. Both binaries include the same explicit uniform benchmark setting.

## Qualified frame results

Times are the arithmetic mean of the 30 retained rounds, in milliseconds.

| Host | Pair | Input | Cores | Stage | Before | After | Speedup |
|---|---:|---|---:|---|---:|---:|---:|
| r5900xt | 1 | photo | 1 | encode | 13.856 | 9.598 | 1.444× |
| r5900xt | 1 | screen | 4 | encode | 7.652 | 6.321 | 1.211× |
| r5900xt | 1 | screen | 4 | decode | 6.544 | 6.253 | 1.047× |
| i265 | 0 | photo | 1 | encode | 8.323 | 5.745 | 1.449× |
| i265 | 0 | photo | 1 | decode | 6.569 | 4.527 | 1.451× |
| i265 | 0 | photo | 4 | decode | 1.949 | 1.371 | 1.422× |
| i265 | 1 | photo | 4 | decode | 1.988 | 1.342 | 1.481× |

The [r5900xt receipt](uniform_frames_r5900xt_2026-11-09.json) and
[i265 receipt](uniform_frames_i265_2026-11-09.json) retain every cell's C controls,
raw means, qualification, input/stream/result/log/binary hashes and source hashes.
On i265 a real system cpuset confines each cell to P-cores 2 or 2–5, with a
12 GiB memory cap and zero swap; the workload runs as the invoking user.

## Counters and correctness

A separate 300-frame one-core photo run on r5900xt counts only the codec loop,
with exact byte/pixel checks. Encoding uses 25.2% fewer cycles and 25.3% fewer
instructions; decoding uses 27.2% fewer cycles and 20.1% fewer instructions.
These are measurements of that input, not projections to other content.
The [counter receipt](uniform_counters_2026-11-09.json) records raw counts and
resource/log identities. The v3 disassembly contains `vpmulhuw` and `vpshufb`.
The decoder profile still exposes GCLI/unary decoding as an optimization candidate.

Exhaustive tests cover every u16 coefficient pattern at every valid GCLI/GTLI,
both directions, across seven available dispatch permutations. Mixed-group
exact-length tails 0–97 and malformed GCLI values 16–255 retain scalar output,
errors and partial writes. Workspace clippy with warnings denied and all 31
product units pass. Whole-frame gates pass 38/38 smoke, 1404/1404 knobs and
816/816 lossless, with agreeing rejections reported separately. no_std compile
checks pass for aarch64, i686 and wasm32, plus the AVX-512 feature build. This is
not native ARM execution evidence.

Reproduce with `just uniform-quant-test`, `just perf-adoption`,
`just perf-adoption-analyze` and `just uniform-profile`. The paired runner accepts
`--cpuset` for hybrid hosts. Raw artifacts are retained at the receipt paths.
The profile tool now accepts an explicit gated stream and uniform setting; it
also preserves readable recordings on mapped storage that rejects ownership changes.

Resource receipts:

```text
r5900xt build/tests: rc=0 68s | peak-RSS 0.64GiB | min-avail 47244MiB | peak-load 2.12
r5900xt identity/portability/profile: rc=0 42s | peak-RSS 0.40GiB | min-avail 44047MiB | peak-load 1.31
r5900xt paired frames: rc=0 92s | peak-RSS 0.21GiB | min-avail 47951MiB | peak-load 1.88
i265 paired frames: rc=0 43s | peak-RSS 0.11GiB | min-avail 22686MiB | peak-load 2.32
```
