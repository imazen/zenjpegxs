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
Special NLT/Star-Tetrix/Sd/multi-column stream gates remain required. Inspect source and current results
before updating this list.

Special-stream audit found that Decoder::new accepted Sd equal to the component count while
the C frame scan rejects it. The correction is under verification. C whole-frame Cpih output
uses LSB alignment even when MSB output is requested; preserve that separate path behavior.
