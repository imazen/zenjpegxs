# Deterministic Sd-tail validation — 2026-11-06

This record covers patch 0001 and source `71d0b4dd`. The [memory-check follow-up](VALIDATION-MEMCHECK-2026-11-06.md) records patch 0002 and the expanded current gate.

Implementation: `71d0b4ddcd0b2ba5439b916508d94185e53e759a`.
Oracle: SVT-JPEG-XS base `01bc7cc7123d2e4a3e330632fabec873f3cee62b` plus
[the explicit final-Sd-precinct patch](../reference/patches/README.md).
The 686 pristine reference blobs still match the pinned upstream tree.

## Change and regression evidence

The old final-precinct row count was a remainder, so an exact multiple copied zero rows into
uninitialized C colour-transform storage. The C patch and Rust correction copy
`min(precinct_height, height - first_row)`. They reconstruct the real coefficients; neither
silences the finding by substituting zero samples or weakening the comparison.

With only C patched, the original Rust code failed all four previously blocked fixtures,
while C scalar/all-CPU and repeated C calls agreed. The recorded first differing bytes were:

| Case | Plane/byte | Old Rust | Corrected C |
|---|---|---:|---:|
| rctfb-sd1-d8 | 0/2132 | 245 | 0 |
| rctfb-sd1-d10 | 0/4264 | 117 | 0 |
| rctfb-sd1-d12 | 0/4260 | 230 | 165 |
| tetrixfb-sd1-d8 | 0/2109 | 236 | 255 |

After correcting Rust, all four run as ordinary strict identity cases by default. An additional
72 full/partial-tail cases cover vertical levels 0/1/2, heights 31/32/33/34, depths 8/12,
RCT with one/two Sd components, and Star-Tetrix with one Sd component.

## Measured results

- Expanded special streams: **128/128** valid streams, **2** agreeing rejections out of **130** selected,
  **0** oracle blockers and **0** pixel failures, on x86 and native ARM.
- Repeated C scalar/one-thread and all-CPU/eight-thread calls agree. Rust one/four workers,
  both MSB requests and allocated strided padding match exactly.
- Ordinary x86 format/depth/rate matrix: **1488/1488**, plus **192** agreeing rejections.
- Workspace tests and clippy pass. Kernel gates execute **8** native x86, **9** native ARM,
  and **16** AVX-512 SDE token permutations against actual C exports.
- WASI SIMD128 fixtures: **38/38**; the no_std wasm32-unknown-unknown build passes.

The ARM wrapper reported `rc=0 24s | peak-RSS 0.39GiB | min-avail 29341MiB | peak-load 2.32`.
These are correctness gates over enumerated synthetic inputs, not exhaustive conformance or
performance comparisons. Earlier unpatched-oracle results remain in the
[historical validation record](VALIDATION-2026-11-06.md).

## Reproduction and artifacts

Use `just verify-reference`, `just special` (or `just special all`), `just test`, `just clippy`,
`just identity matrix`, `just check-target`, `just wasm-simd`, and `just sde /path/to/sde64`.
There is no longer a selector that excludes the four repaired cases.
The C oracle build requires CMake, Ninja, a C compiler and `patch`; it builds an isolated patched copy.

Full before/after logs and their hash manifest are preserved on i270 at
`/mnt/v/output/zenjpegxs/sd-tail-2026-11-06/`.
Manifest SHA256: `e6e096624cb9eb842fa18a91e92755336f9bf9b06a7db0e8337085ce2f17af25`.
The manifest records the implementation commit, pinned reference, patch SHA256, checked upstream
head and each log's SHA256. The before-Rust-fix log is deliberately failing regression evidence.

## Upstream check

Upstream `main` at
[`4d7e116c3ef259529a0917060e5b113834ed4894`](https://github.com/OpenVisualCloud/SVT-JPEG-XS/blob/4d7e116c3ef259529a0917060e5b113834ed4894/Source/Lib/Decoder/Codec/Decoder.c)
still has the faulty final-Sd copy count and allocates this colour-transform buffer with
`SVT_MALLOC`. Its recent frame-coefficient calloc change addresses a different buffer.
