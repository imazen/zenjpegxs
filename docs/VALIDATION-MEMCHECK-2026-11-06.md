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
The full updated C unit suite passes 12,426 tests, with 18 existing hardware/configuration skips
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
never overwritten. Full upstream unit Memcheck is being supervised separately; an in-progress run
is not evidence of a completed clean sweep.

Logs and progress: `/home/lilith/tmp/zenjpegxs-valgrind-20261106/` on i270. Source/binary identities,
verified PID, stage and last check live in `progress.json` beside the logs. The final artifact pointer
and hashes are recorded after completion. The full C++ sweep was stopped/resumed briefly to serialize
other checks; its elapsed duration is not a performance measurement.
