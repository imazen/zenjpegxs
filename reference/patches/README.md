# Explicit C oracle patches

Base: SVT-JPEG-XS `01bc7cc7123d2e4a3e330632fabec873f3cee62b`.
`just verify-reference` verifies the untouched source under `reference/SVT-JPEG-XS`.
The test-only build copies that tree into Cargo's OUT_DIR, applies the listed patches in order with
`patch --fuzz=0`, and builds the copy. Source-copy and CMake cache paths include a patch-content
cache key. An interrupted source preparation fails explicitly rather than using a partial copy.
Normal Rust dependencies and WASM builds do not link this oracle.

## 0001-copy-full-final-sd-precinct.patch

The whole-frame colour-transform decoder copied `height % precinct_height` rows for its final
Sd precinct. A full final precinct therefore copied zero rows into an uninitialized C buffer.
The correction copies `min(precinct_height, height - first_row)` rows. It restores the missing
coefficients rather than substituting zero samples. Rust uses the same corrected row extent.

Patch SHA256: `48743b8877bec33c93cfe1a743c2ab8b1d2d65b20717735d3677ad3c9a5256c5`.
The oracle identity is **pinned base + the listed patches**, not pristine upstream output.

Checked upstream `main` on 2026-11-06: head
[`4d7e116c3ef259529a0917060e5b113834ed4894`](https://github.com/OpenVisualCloud/SVT-JPEG-XS/commit/4d7e116c3ef259529a0917060e5b113834ed4894).
Its [Decoder.c](https://github.com/OpenVisualCloud/SVT-JPEG-XS/blob/4d7e116c3ef259529a0917060e5b113834ed4894/Source/Lib/Decoder/Codec/Decoder.c)
still has the zero-remainder copy and allocates `buffer_tmp_cpih` with `SVT_MALLOC`.
Recent coefficient-buffer calloc/alignment changes do not correct this separate copy count.
No upstream issue, comment, or pull request was posted.

The four former oracle-blocked fixtures now run by default with all other special streams.
Full/partial tails at vertical levels 0/1/2, depths 8/12 and heights 31/32/33/34 extend the gate.
RCT cases use one/two Sd components; Star-Tetrix cases use one. Each compares C scalar/one-thread,
all-CPU/eight-thread, and repeated C calls with Rust one/four workers and both alignment requests.
Before the Rust fix, the patched C oracle was deterministic and exposed four Rust pixel failures.
After the fix the expanded gate passes 128/128 valid streams plus two agreeing rejections.

## 0002-copy-all-sd-precinct-rows.patch

Without a whole-frame colour transform, the per-precinct output treated each undecomposed
component as a one-row V0 transform. V1/V2 precincts can contain two/four raw rows, so the
other output rows were left unwritten. The correction scales each available coefficient row
through the existing one-row scratch buffer, preserving output stride and MSB handling.

Patch SHA256: `8540a16e4ce58e598c667d7495c3c989b58b9666173de137ba2c4512fdc14ab1`.
It is the C change from [fork commit e877ad14](https://github.com/lilith/SVT-JPEG-XS/commit/e877ad14277e),
applied to the pinned source with zero fuzz. All 686 pristine reference blobs remain unchanged.
The build cache key includes the ordered contents of all listed patches.

Before correcting Rust, the second patched oracle exposed 32 pixel failures in the 48 new
non-Cpih tail cases (16/48 passed). Correcting all serial, parallel, and slice-overlap output
paths gives 200/200 valid special-stream identities plus two agreeing rejections on x86 and native ARM.
The expanded gate includes 24 streams that keep per-precinct RCT active alongside a raw alpha component.
The earlier 128/128 ARM measurement used patch 0001 only; it is historical evidence for that revision.

The upstream fork's `fix-final-sd-precinct` branch contains the first correction and its regression.
The `fix-memory-checks` branch adds this row-copy correction, sanitizer startup and logging-test fixes.
No upstream issue, comment, or pull request was posted.

## 0003-reconstruct-short-first-slice.patch

A first/only slice with one or two actual precincts and a larger advertised Hsl
left pixels unwritten: the slice worker deferred them, while final overlap
reconstruction returned early based on nominal capacity. The correction checks
the actual first-slice precinct count. Rust uses the same bound in both its
serial and component-parallel reconstruction schedules.

Patch SHA256: `2ead2edeace520fe7437af5640dc018365a0b8eb735ebc4f54f026bcd34dd598`.
The original 686 reference blobs remain untouched. A real-stream regression
changes only PIH Hsl on short lossless frames, keeping coefficients and slice
markers intact, and compares decoded pixels against the ordinary stream's C
output. It covers V1/V2, 8/10 bits, RCT off/on, and Rust worker budgets 1/4.
Both Rust and the previous C oracle failed the V1, height-2, 8-bit non-RCT case
before correction. All 17 product unit tests pass after correcting both sides.
The upstream whole-frame IDWT fixtures independently exposed 80 numerical
short-frame failures before this correction. The complete native ARM transform
selection subsequently passed 4548/4548, including all 3000 inverse grid points,
with nine Rust dispatch permutations per case. See the
[coverage record](../../docs/UPSTREAM-COVERAGE-PARITY.md) for scope and receipts.
