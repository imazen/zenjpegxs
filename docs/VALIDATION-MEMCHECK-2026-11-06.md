# Memory-check follow-up — 2026-11-06

The C test oracle remains base `01bc7cc7123d2e4a3e330632fabec873f3cee62b` plus
[both explicit row corrections](../reference/patches/README.md). The 686 pristine source blobs
were re-verified unchanged. Public C fixes live in [lilith/SVT-JPEG-XS](https://github.com/lilith/SVT-JPEG-XS),
branch `fix-memory-checks`, on top of the original `fix-final-sd-precinct` branch. No upstream PR was posted.

## Second row reconstruction fix

C's per-precinct output previously wrote only one row of an undecomposed component. Under V1/V2,
its precinct contains two/four raw coefficient rows. Rust mirrored this behavior, leaving rows at
the caller's previous values. Both now scale every available row through the existing scratch buffer.
Serial, parallel, and slice-overlap reconstruction share the corrected private Rust output helper.

The upstream analytic regression adds 36 cases: V0/V1/V2, heights 4–9, 8/12-bit output with stride
padding and coefficients varying by row and column. Before the fix: 12/36 pass, 24/36 fail.
After: 36/36 pass, alongside all 36 original whole-frame tail regressions.
At fork source `9623b216`, the full updated C unit suite passes 12,426 tests, with 18 existing hardware/configuration skips
and 47 existing disabled tests. The focused 78-case set passes Valgrind and AddressSanitizer/UBSan.
The helper tests now register without AVX-512 startup instructions and run on AVX2+BMI2 CPUs.
The logging-test child destroys its joined thread container before `_exit()`; Valgrind's previous
64-byte possible-leak report is gone, with all logging assertions unchanged.

With C patch 0002 but old Rust, 32/48 newly added non-Cpih streams fail exact pixel identity;
16/48 V0 controls pass. After the Rust correction, the expanded special gate passes **200/200**
valid streams plus two agreeing rejections, no oracle blockers, and no failures on x86 and native ARM.
Workspace tests and clippy pass. The ordinary matrix passes 1,488/1,488 valid cells with 192 agreeing
rejections out of 1,680 selected. Implementation commit: `10edbb5b`. An additional 24 RCT-plus-raw-alpha boundary streams
are committed in `6fe05494`; they keep per-precinct RCT active while the alpha component uses the
corrected row output. The full 200-case gate passes on native ARM at that source revision.
Native ARM workspace tests and nine kernel-dispatch permutations also pass at source `783f574b`.

The actual special-stream executable and C oracle also pass **200/200** under Valgrind, with two
agreed rejections and zero Memcheck errors, definite leaks or indirect leaks. The report includes
48 possibly lost bytes and 548 still-reachable bytes from Rust libtest/runtime allocations.
`just memcheck-runtime <new-log-directory>` reproduces the same 48/548-byte result with an empty
libtest diagnostic that links no codec and makes no C calls. No suppressions were added.
The C++ focused test parent freed every allocation and its children have zero possible leaks.

## Running checks

`just memcheck-special <new-log-directory>` builds the actual special-stream test executable and
runs it under Valgrind with origin tracking, full leak checks and an error exit status. The directory
retains Cargo build metadata, compiler output, test output, and Memcheck output; existing logs are
never overwritten. The full original upstream unit sweep completed at source `62ff8c39`: 12,386 passed, 22 skipped,
47 disabled, zero Memcheck errors, and zero allocations remaining in the parent. Valgrind masks
AVX2 GFNI, causing one additional skip relative to the original native run. One logging child
reported 64 possibly lost bytes; the fixed 78-case run has zero possible leaks in those children.
This full original sweep and the focused fixed checks use distinct source revisions; no second
full Memcheck sweep of the updated binary is claimed.

Artifacts on i270: `/mnt/v/output/zenjpegxs/memory-check-2026-11-06/`.
Mirror on tower: `/mnt/user/coefficient/output/zenjpegxs/memory-check-2026-11-06/`.
The manifest and three representative log hashes agree on both copies. `provenance.json` and
`progress.json` contain source/binary identities, stage, commands' logs and final counts.
`SHA256SUMS.json` SHA256: `eff03a383860747e8970168ef63fcda82259a29c1eaee74cccdba8fa57a80440`.
The full C++ sweep was stopped/resumed to serialize other checks; elapsed duration is not a
performance measurement. Wrapper: `rc=0 3464s | peak-RSS 0.72GiB | min-avail 25215MiB | peak-load 2.00`.
Final clippy and no_std `wasm32-unknown-unknown` checks pass after the added alpha cases.
The native ARM Cargo output created for these checks was removed after completion; the checkout
is clean and its lock released. The existing fuzz service was left running.


## Follow-up audit of reported skips and disabled instances

At fork source `023e98fbbc5fe27c0c33d920cee8c5568d32cc67`, the two H=1/V=2 configuration
skips are replaced by `BadParameter` and empty-output assertions. Valid encoding assertions remain
unchanged. All 30 four-component configurations pass natively and under Valgrind, with zero errors
and no allocations left at exit. Full native suite: **12,428 passed, 16 hardware skips, 47 disabled**.

The 47 disabled x86 instances are 8 dequantization timing benchmarks, 38 inverse-DWT timing
benchmarks, and one VLC matrix-printing diagnostic. They remain explicit opt-in tools; enabled
correctness counterparts already test those operations. No timing campaign was run.

The 16 explicitly skipped AVX-512 tests plus the GFNI case masked by Valgrind pass under SDE
Sapphire Rapids emulation: **17/17 completed, zero skips/failures**. A strict JSON checker verifies
that every requested case actually completes; a native control with genuine hardware skips is
rejected by that checker. This adds emulated instruction execution, not native AVX-512 hardware or
Memcheck coverage for those instructions. Legacy early-return fixtures still limit the interpretation
of aggregate GoogleTest pass counts.

Public reproduction: [fork skip audit](https://github.com/lilith/SVT-JPEG-XS/blob/fix-memory-checks/documentation/tests/SkippedAndDisabled.md).
No upstream PR or comment was posted.

Artifacts checked on i270: `/mnt/v/output/zenjpegxs/skip-audit-2026-11-06/`.
Mirror: tower `/mnt/user/coefficient/output/zenjpegxs/skip-audit-2026-11-06/`.
Three seeded random file hashes agree across copies. The per-file manifest `SHA256SUMS.json`
has SHA256 `a97941abc6094576f023efe68fe1656639a6244d13477ff20419e0432f98bf20`.
Source, binary hash, selected ISA test names and exact counts are in `provenance.json`.
