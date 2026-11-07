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
