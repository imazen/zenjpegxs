# Explicit C oracle patches

Base: SVT-JPEG-XS `01bc7cc7123d2e4a3e330632fabec873f3cee62b`.
`just verify-reference` verifies the untouched source under `reference/SVT-JPEG-XS`.
The test-only build copies that tree into Cargo's OUT_DIR, applies the listed patch with
`patch --fuzz=0`, and builds the copy. Source-copy and CMake cache paths include a patch-content
cache key. An interrupted source preparation fails explicitly rather than using a partial copy.
Normal Rust dependencies and WASM builds do not link this oracle.

## 0001-copy-full-final-sd-precinct.patch

The whole-frame colour-transform decoder copied `height % precinct_height` rows for its final
Sd precinct. A full final precinct therefore copied zero rows into an uninitialized C buffer.
The correction copies `min(precinct_height, height - first_row)` rows. It restores the missing
coefficients rather than substituting zero samples. Rust uses the same corrected row extent.

Patch SHA256: `48743b8877bec33c93cfe1a743c2ab8b1d2d65b20717735d3677ad3c9a5256c5`.
The oracle identity is **pinned base + this patch**, not pristine upstream output.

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
