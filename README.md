# zenjpegxs

A safe Rust translation of [SVT-JPEG-XS](https://github.com/OpenVisualCloud/SVT-JPEG-XS), pinned to
`01bc7cc7123d2e4a3e330632fabec873f3cee62b` (0.10.0).

The encoder and decoder match the pinned C oracle in the enumerated differential suites, including
1,728/1,728 CPU-profile cells and 38/38 WASI runtime fixtures. Native ARM, AVX-512 emulation,
and the original 128/128 special-stream cases on x86/ARM also pass. With both explicit
[Sd row corrections](reference/patches/README.md), the expanded gate passes 200/200 on x86 and native ARM;
Rust includes the same corrections.
This is an unpublished port in progress. See [PORTING.md](PORTING.md) for coverage and verification.

The product crate forbids unsafe code and uses archmage/magetypes 0.9.31-beta.2 with attune dispatch.
The separate `zenjpegxs-cref` crate is reserved for the test-only C oracle.
An unpublished [C ABI adapter](docs/UPSTREAM-TESTS.md) also runs selected original
upstream C++ fixtures against Rust while preserving their assertions.

Run `just check` or `just special` from the repository root. Builds require Rust 1.89 or newer.
The C test oracle also requires CMake, Ninja, a C compiler, and `patch`.
The [performance protocol](benchmarks/README.md) compares persistent C and Rust frame calls on frozen real-image inputs.
The [2026-11-06 RGB8 measurements](benchmarks/performance_2026-11-06.md) record the measured baseline.
The [current RGB8 comparison](benchmarks/current_vs_c_2026-11-07.md) measures
all 468 configurations after the decoder loop changes: aggregate Rust/C time
ratios are 0.870 encode and 1.078 decode on the measured host.
The [CPU, allocation and causal profiles](benchmarks/profiling_2026-11-06.md) identify targets for optimization.
The [decoder inner-loop update](benchmarks/inner_loops_2026-11-07.md) records C-style
bitplane, scaling and inverse-wavelet loops, with a four-configuration timing refresh.
Use [`Encoder::encode_into`](docs/ENCODER-OUTPUT-REUSE.md) to reuse encoded bytes
and packet storage across frames.

Code is available under AGPL-3.0-only or an Imazen commercial licence. Translated upstream code retains
the [BSD-2-Clause-Patent notice](LICENSE-UPSTREAM-BSD-2-Clause-Patent.md).
Public release requires a separate decision.

You are solely responsible for determining if your use of JPEG XS requires any additional licenses.
Imazen is not responsible for obtaining any such licenses, nor liable for any licensing fees due, in connection with your use of JPEG XS.
