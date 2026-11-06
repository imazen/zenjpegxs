# zenjpegxs

A safe Rust translation of [SVT-JPEG-XS](https://github.com/OpenVisualCloud/SVT-JPEG-XS), pinned to
`01bc7cc7123d2e4a3e330632fabec873f3cee62b` (0.10.0).

The encoder and decoder match the pinned C oracle in the enumerated differential suites, including
1,728/1,728 CPU-profile cells and 38/38 WASI runtime fixtures. Native ARM, AVX-512 emulation,
and determinate special-stream gates also pass. Four whole-frame Cpih+Sd cases remain blocked
by nondeterministic C output.
This is an unpublished port in progress. See [PORTING.md](PORTING.md) for coverage and verification.

The product crate forbids unsafe code and uses archmage/magetypes 0.9.31-beta.2 with attune dispatch.
The separate `zenjpegxs-cref` crate is reserved for the test-only C oracle.

Run `just check` from the repository root. Builds require Rust 1.89 or newer.

Code is available under AGPL-3.0-only or an Imazen commercial licence. Translated upstream code retains
the [BSD-2-Clause-Patent notice](LICENSE-UPSTREAM-BSD-2-Clause-Patent.md).
The upstream patent grant covers its contributors' contributions; the wider JPEG XS patent position
has not been verified. Public release requires a separate decision.
