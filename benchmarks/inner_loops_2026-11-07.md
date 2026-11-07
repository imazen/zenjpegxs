# Matching C decoder inner loops

The user requested C's inner-loop approach after the
[assembly comparison](decode_assembly_2026-11-07.md). Changes retain safe Rust,
runtime tier dispatch, zero steady-state allocation and all pre-existing oracle
expectations. The [ISO edition 3 archive](https://standards.iso.org/iso-iec/21122/-5/ed-3/en/ISO_IEC_21122-5_ED-3.zip)
is recorded in PORTING.md for later conformance testing; it is not used here.

## Active-group bitplane unpacking

The decoder clears the output line once, compares 32 unsigned GCLI values per
mask, and visits active groups in stream order using trailing-zero scans and
`active &= active - 1`. Four BMI2 extractions assemble one packed 64-bit group,
as in C; the full-group store uses a fixed four-element destination. The
partial coefficient group stays outside that loop. Other tiers use the same
algorithm through magetypes and a portable bit transpose.

Corrupt GCLI preserves the bounded plane read, per-lane truncation, budget
error position and omitted-tail sign count. The existing kernel oracle test
now also covers widths 127/128/129 and 255/256/257, across dispatch permutations.
All six unchanged native frame suites pass: smoke 38/38, matrix 1,488/1,488,
knobs 1,404/1,404, geometry 728/728, lossless 816/816 and profiles 1,728/1,728.
The existing special, reuse, row-boundary, worker-lifecycle and three bounded
corruption gates also pass through `just optimization-gates`.

Source snapshot: `6348adbd9ab93226a1c551ed01d1cbf0efdbe156`.
Remote validation log: `r5900xt:~/tmp/zenjpegxs-inner-unpack-gates-20261107.log`.

```text
run-heavy: done rc=0 92s | peak-RSS 0.68GiB | min-avail 46838MiB | peak-load 2.89
```

Assembly inspection of that first candidate found an outlined group-reader
closure. The final reader helpers inline into the tier function, keeping the
four `pext` instructions and direct eight-byte store inside the active-group
loop. The only remaining `memcpy` sites are GCLI padding and the partial group,
outside that loop. The same full validation passes again:

```text
run-heavy: done rc=0 59s | peak-RSS 0.32GiB | min-avail 46785MiB | peak-load 1.45
```

Final unpack snapshot `034cda03ea41c798e65636971dc6cce6b48638d0`, executable
`2363e61cd11a8e4ea251d7569fb6f04e7e40ee2572d0932c942632082a815d7a`.
For the existing 300-frame photo 1003 / 1024×768 / 4 bpp / one-core RCT window:

| Counter | Before, f71e36fb | Unpack candidate |
|---|---:|---:|
| Instructions | 31,149,672,335 | 23,817,926,448 |
| Branches | 4,629,982,748 | 3,286,317,261 |
| User cycles | 9,769,982,999 | 7,342,131,293 |

Pixel parity passes. The four-cell pilot's before/after Rust decoder median
ratios are 1.268/1.308 (RCT, one/four cores) and 1.254/1.394 (independent RGB).
C decoder controls also move: 0.846/0.947 and 0.910/0.969 respectively; one C
encoder control moves 1.291. This single pilot does not isolate patch impact.
It does not replace the historical 468-cell comparison. Repeated final controls
are required before a broader latency claim.

Raw runs are initially retained at `r5900xt:~/tmp/zenjpegxs-inner-results-20261107/`:
`pilot-before-1`, `pilot-unpack-1`, `pilot-unpack-inline-1`, `stat-unpack`,
`stat-unpack-inline`, both comparison JSON files and both disassemblies.
Each staged executable has its immutable source archive. The staging helper
also accepts a pre-exported git archive and verifies its embedded commit ID,
allowing builds on another host without a checkout there.

## Sixteen-pixel scaling

Output conversion now uses two eight-lane i32 vectors, uniform arithmetic
shifts and saturating narrowing, then stores sixteen bytes or sixteen words.
The word path also applies the existing MSB alignment. Scalar tails and cases
outside the proven bounds retain the original wide expression.

The initial offset addition still wraps as i32. For nonzero shifts, clamping
that biased value to `[-round, (max << shift) - round]` before rounding gives
the same saturated output as the wide expression. The fast path requires both
bounds and `max << shift` to fit i32, so its rounded sum cannot overflow.
This preserves extreme values without widening every normal vector lane.
Zero shifts and unrepresentable bounds take the exact existing fallback.

The unchanged C kernel oracle, all six native frame suites, special/reuse/row
gates and three corruption gates pass. An added regression covers full vector
blocks, tails, untouched output suffixes, extreme offsets/rounding, shifts
0/1/8/12/24/31/32/63 and word MSB shifts across dispatch permutations.
Source snapshot `628131d50f05ddffedd7177e1a8b9368759f0702`.

```text
run-heavy: done rc=0 61s | peak-RSS 0.33GiB | min-avail 46975MiB | peak-load 1.57
```

Measured executable:
`df5d4c6bffa074027b50cbc8c8b535db3f16e7b6229f0dd8ca0eb393bc9b0727`.
Its normal eight-bit loop uses `vpaddd`, `vpmaxsd`/`vpminsd`, 32-bit arithmetic
vector shifts, `vpackssdw`/`vpackuswb` and a sixteen-byte store. LLVM selects
`vpsravd` despite the uniform shift API; the normal loop no longer widens to
64-bit lanes. Wide code remains in the fallback/tail. This matches C's packed
32-bit approach without assuming identical compiler instruction selection.

The same 300-frame window records 22,060,895,864 instructions,
3,244,153,877 branches and 6,487,047,901 user cycles, with pixel parity.
The scaling-versus-unpack pilot's Rust decoder median ratios are 1.030/1.124
(RCT) and 1.124/1.084 (independent RGB), one/four cores. C decoder controls
move 0.873/1.012 and 0.925/1.007. These remain single-launch observations.
Artifacts: `performance-scale{,.json,.source.tar}`, `stat-scale`,
`pilot-scale-1`, `compare-scale-1.json`, `asm-scale8.txt`, `asm-scale16.txt`.

## Typed horizontal inverse wavelets

The low-band choice now occurs before dispatch. A private generic coefficient
trait produces separate u16/i32 implementations, with no representation branch
in the vector loop. Whole-row slices establish low/high/output extents before
fixed eight-input/sixteen-output blocks. The previous even block stays in a
vector value. LLVM emits `vperm2i128` plus `vpalignr`, matching C's vector carry
sequence, with no per-block bounds tests in either typed bulk loop. Some high
neighbor construction and shift instruction choices still differ from GCC.

The full native gates pass again, including all six frame suites and bounded
corruption. Source snapshot `856bcd09a6ad104abe4e3b6ecd207c54abdfa146`;
executable `1efeeb2f8125bc7901dd18951640e67b9472bc072c521c7f3722e28513ec1552`.

```text
run-heavy: done rc=0 62s | peak-RSS 0.37GiB | min-avail 46857MiB | peak-load 2.41
```

The 300-frame photo window records 20,506,300,649 instructions,
2,763,865,262 branches and 6,387,256,237 user cycles, with pixel parity.
The first wavelet-versus-scaling pilot shows mixed movement: Rust decoder
median ratios are 1.169/1.156 for RCT and 1.037/1.034 for independent RGB.
One unrelated Rust encoder arm moves 0.767; repeated final controls investigate
that observation instead of treating the first pilot as a stable speed estimate.

## Repeated four-cell controls

Three complete launches of the preserved f71e36fb binary and three of the
typed-loop 1efeeb2f binary use protocol 7, the same four photo configurations,
30 interleaved rounds per arm and identical stream hashes. All global reliability
and completeness checks pass. Ratios below are before/after geometric means of
per-run medians, so values above one indicate a lower candidate time.

| Preset | Cores | Rust decode | C decode control | Rust encode control |
|---|---:|---:|---:|---:|
| RCT | 1 | 1.439 | 0.731 | 0.990 |
| RCT | 4 | 1.693 | 1.008 | 0.987 |
| Independent RGB | 1 | 1.447 | 0.713 | 0.979 |
| Independent RGB | 4 | 1.603 | 1.014 | 0.918 |

This is a one-photo subset, not a rerun of the 468-cell representative grid.
Single-core C decode controls move substantially. Both builds use GCC 15.2.0,
CMake Release/NDEBUG, NATIVE=OFF and JPEGXS_LTO=OFF; the three inspected C
kernel symbols retain their sizes while their linked addresses change.
The observations do not establish why that control moves or how much of the
latency difference is causal. No claim of closing the full-set C gap follows.

The independent-RGB/four-core Rust encoder medians are 2.640/2.710/2.725 ms
before and 3.469/2.730/2.659 ms after. Its 8.9% higher geometric-mean time is
driven by the first candidate launch; subsequent launches are near the baseline.
That observation is retained, not excluded as an outlier. Other Rust encoder
controls are 1.1–2.2% slower in these launches despite unchanged encoder source.

Details: `compare-final-repeats.json`, `pilot-before-{1,2,3}` and
`pilot-idwt-{1,2,3}` under the raw run directory above. These descriptive
controls do not provide population confidence intervals.
