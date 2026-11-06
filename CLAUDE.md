# zenjpegxs project instructions

Read README.md, PORTING.md and justfile before changing the port.
The product is safe Rust (`forbid(unsafe_code)`). C reference use belongs only in the test oracle crate.
Keep `reference/SVT-JPEG-XS` read-only. The oracle revision is
01bc7cc7123d2e4a3e330632fabec873f3cee62b, built with CMake Release/NDEBUG.
Preserve integer widths, quantization rounding, band cache state, buffer layouts and slice-boundary recalculation.
Whole-frame encoder byte identity and decoder pixel identity decide parity; a compilation is not that evidence.
Do not weaken an existing gate to make the port pass. Enumerate missing coverage before reporting passing cells.

## Known Bugs / incomplete translation

Ordinary smoke (38/38), matrix (1488/1488), knobs (1404/1404), geometry (728/728),
lossless (816/816), and expanded CPU profiles (1728/1728) pass their enumerated identity gates.
Configuration rejections are counted separately. The profile gate includes Rust decoder workers 1/4.
Encoder and decoder use scoped workers; WASI runtime fixtures pass 38/38. Bounded corruption and
x86 dispatch gates pass. Native ARM matrix (1488/1488) and kernel dispatch gates pass. LowCpu scratch layout now
follows C component-worker V1/V2 offsets and rotations, with changed/repeated frame checks.
Determinate NLT/Star-Tetrix/Sd/multi-column gates pass 52/52 on x86 and ARM with 2 agreeing rejections.
Four whole-frame Cpih+Sd cases remain oracle-blocked: C leaves its final colour-transform rows
uninitialized when height%precinct_height==0, and repeated scalar C decodes differ. `just special all`
retains exact comparisons and fails on those cases; never turn that blocker into an identity pass.
`just special` selects determinate cases. Sd==comps validation, whole-frame output alignment,
and subsampled-Sd oracle allocation geometry are corrected. See PORTING.md for measured evidence.
