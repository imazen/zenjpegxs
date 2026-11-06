# zenjpegxs project instructions

Read README.md, PORTING.md and justfile before changing the port.
The product is safe Rust (`forbid(unsafe_code)`). C reference use belongs only in the test oracle crate.
Keep `reference/SVT-JPEG-XS` read-only. The oracle revision is
01bc7cc7123d2e4a3e330632fabec873f3cee62b, built with CMake Release/NDEBUG.
Preserve integer widths, quantization rounding, band cache state, buffer layouts and slice-boundary recalculation.
Whole-frame encoder byte identity and decoder pixel identity decide parity; a compilation is not that evidence.
Do not weaken an existing gate to make the port pass. Enumerate missing coverage before reporting passing cells.

## Known Bugs / incomplete translation

Initial translation compiles but has no differential evidence yet. Required work remains:
parallel slice execution, precise LowCpu temporary scheduling, the cached 13-line RCT prepass,
C FFI oracle and whole-frame identity matrix, special hand-built decoder streams, corrupted-stream fuzzing,
and SIMD tier parity. Inspect current source and measured test output before editing this list.
