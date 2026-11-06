# C to Rust port map

Reference: [SVT-JPEG-XS](https://github.com/OpenVisualCloud/SVT-JPEG-XS) commit
`01bc7cc7123d2e4a3e330632fabec873f3cee62b` (0.10.0), BSD-2-Clause-Patent.
The product crate forbids unsafe code. `zenjpegxs-cref` is test-only and unpublished.

## Remaining oracle limitation

Four selected whole-frame Cpih + Sd streams have no stable C pixel oracle. The final Sd copy
uses `height % component_precinct_height` even when the remainder is zero, leaving the last
rows of C's colour-transform buffer uninitialized (`Decoder.c:981–983`). Repeated scalar C
calls differ on the identical stream. Rust uses initialized storage and retains C's copy count;
there is no single C output to reproduce for that undefined tail.
`just special all` runs exact comparisons and fails on these oracle blockers. `just special`
selects the determinate cases explicitly. No mismatching pixels are accepted as identity.

The determinate special-stream gate passes 52/52 valid streams and two agreeing rejections on
native ARM. It covers quadratic/extended NLT, both Star-Tetrix CFA layouts and Cf variants,
10/12-bit whole-frame output, RCT fallback, Sd subsampling, multiple precinct columns, proxies,
MSB requests, strided padding, and Rust workers 1/4 against C scalar/one-worker and all-CPU/eight-worker.
Whole-frame C colour-transform output stays LSB-aligned regardless of the MSB request; the Rust
port preserves that path-specific behavior. WGT entries are compacted over existing bands,
whereas the internal global-band table contains holes.

Encoder slices run in scoped workers over disjoint fixed output windows with persistent DWT contexts.
Decoder unpacking runs over disjoint coefficient chunks, then independent components reconstruct
in scoped workers; RCT components retain their coupled reconstruction order. WASI and no_std use one worker.
The oracle is CMake Release/NDEBUG with JPEGXS_LTO=OFF. All 686 reference blobs match the pinned Git tree.
No threshold or established expectation may be loosened.

Every source file is listed in [the reference inventory](docs/REFERENCE-SOURCES.md).

## Source map

All paths below refer to `Source/Lib` in the reference. “Translated” means written and compiled,
not differential-gated.

| C source | Rust module | Status |
|---|---|---|
| Common/Codec/Pi.c, EncDec.c | pi | Translated |
| Decoder/Codec/BitstreamReader.c | reader | Translated |
| Encoder/Codec/BitstreamWriter.c | writer | Translated |
| Decoder/Codec/ParseHeader.c | header | Translated |
| Encoder/Codec/PackHeaders.c | header | Translated |
| Decoder/Codec/Packing.c | unpack | Translated scalar path; VLC refill branches retained |
| Decoder/Codec/Precinct.c, Dequant.c | unpack, quant | Translated |
| Decoder/Codec/Idwt.c, DwtDecoder.c | idwt, kernels | Translated, including recalc |
| Decoder/Codec/Mct.c, NltDec.c | mct, nlt, kernels | Translated |
| Decoder/Codec/Decoder.c, DecHandle.c | decoder | Frame orchestration translated; API queues replaced with synchronous facade |
| Decoder/Codec/DecThreadInit.c, DecThreadSlice.c, DecThreadFinal.c, DecThreads.c | decoder | Frame/slice ordering translated; scoped unpacking and component reconstruction implemented |
| Decoder/Codec/UnpackShared.c | unpack | Scalar unary path; C run placeholder does no decoding |
| Encoder/Codec/EncHandle.c | encoder | Configuration, headers and slice allocation translated |
| Encoder/Codec/WeightTable.c | weights, weight_tables | Exact initializers plus recalculation translated |
| Encoder/Codec/ProfileLevel.c | profile | Translated |
| Encoder/Codec/PiEnc.c | pi_enc | Translated |
| Encoder/Codec/PrecinctEnc.c | rc | Owned precinct/band state translated |
| Encoder/Codec/RateControl.c, BinarySearch.c | rc, binary_search | Release search/cache traversal translated; direct cost sums replace LUT acceleration |
| Encoder/Codec/Dwt.c, DwtInput.c, NltEnc.c, MctEnc.c | dwt, kernels | Precinct transforms translated; 13-line RCT ring implemented |
| Encoder/Codec/GcStageProcess.c | dwt | Scaling, transforms and GCLI/significance translated; buffer flow needs differential evidence |
| Encoder/Codec/DwtStageProcess.c | encoder, dwt | Dedicated persistent component arenas retain C V1 three-row rotation and V2 scratch offsets/swaps; profile/reuse gate passes |
| Encoder/Codec/Quant.c, QuantStageProcess.c | quant, pack | Translated |
| Encoder/Codec/PackPrecinct.c, PackIn.c, PackOut.c | pack, encoder | Translated |
| Encoder/Codec/PackStageProcess.c, PreRcStageProcess.c | encoder, rc | Rate allocation/packing translated; encoder scoped slice workers implemented |
| Encoder/Codec/FinalStageProcess.c | encoder | Real lossless size, EOC and Lcod compaction translated |
| Encoder/Codec/InitStageProcess.c, PictureControlSet.c | encoder | Owned frame lifecycle; no C queue ABI |
| Common/Codec/ImageBuffer.c | types | Caller-owned strided views |
| Common/Codec/ProfileLevelNames.c, SvtLog.c, SvtUtility.c | facade / integer helpers | C logging and allocation ABI not part of product |
| Common/Codec/Threads/*.c | Rust ownership / scoped threads | C thread/queue wrappers not shipped |
| Common/Codec/common_dsp_rtcd.c, Decoder/Codec/decoder_dsp_rtcd.c, Encoder/Codec/encoder_dsp_rtcd.c | kernels | attune dispatch; x86 tier gate passes |
| Decoder/ASM_*, Encoder/ASM_*, Common/ASM_* | kernels | Generic magetypes kernels; x86 and native NEON gates pass; AVX-512 executes under SDE |

## Bit-exact constraints

Release oracle uses NDEBUG: its debug rate-control cache reset is excluded. Cache index changes and
cache-hit `continue` are preserved. Coefficients remain sign-magnitude u16 through entropy coding,
then signed i16 through inverse lifting. GCLI inverse quantization uses signed int8 interpretation.
Packet windows drop writes beyond their end while advancing the writer position. Reconstruction
uses the non-synchronized slice path and separate overlap state, including its recalculation functions.
Whole-frame colour transforms and non-Cpih Sd components follow their distinct C line-count behavior.

A consolidated [validation record](docs/VALIDATION-2026-11-06.md) separates valid identity cells,
configuration rejections and oracle blockers, with external log locations and hashes.

## Commands and evidence

`just check`, `just fmt`, `just clippy`. `just identity smoke`, `just identity matrix`, `just identity knobs`, `just verify-reference`.
`cargo check --workspace` and the identity gates below pass; counts cover enumerated inputs.

## Measured identity suites (2026-11-06)

- Smoke: 38/38.
- Format/depth/rate matrix: 1488/1488; 192 agreeing rejections out of 1680 selected configurations.
- Expanded CPU profiles: 1728/1728; 576 agreeing rejections out of 2304 selected configurations.
- Entropy/rate-control knobs: 1404/1404; 36 agreeing rejections out of 1440 selected configurations.
- Geometry/slice/profile: 728/728 identity cells; 352 agreeing configuration rejections, reported separately.
- Lossless: 816/816 identity cells; 192 agreeing configuration rejections, reported separately.

The profile gate also reuses an encoder across changed content and a repeated original frame.
Geometry and lossless runs compare Rust threads 1 and 4 and C scalar/one-thread vs all-CPU/eight-thread outputs.
Logs are produced by the just recipes. Counts describe these enumerated suites only, not every supported stream.

Kernel oracle gate: `just test` enables AVX-512 generation and uses archmage's process-wide token
permutation guard. On the initial x86 host it ran eight effective token permutations. Horizontal
DWT/IDWT, inverse vertical branches, forward predictors/updates, scaling, sign conversion, RCT and
quantization/dequantization match the actual exported C scalar symbols over the enumerated domains.
Native aarch64 execution also passes the real-C kernel gate (nine effective token permutations)
and 1488/1488 frame matrix cells, with 192 agreeing rejections. This ARM run used source
`1bb889fd`, Rust 1.97.1; the x86 checks use Rust 1.99.1. The ARM wrapper reported
`rc=0 133s | peak-RSS 0.30GiB | min-avail 29464MiB | peak-load 2.64`.
Full logs are preserved externally; no cross-machine performance comparison is implied.

Bounded corruption gate (`just corruption`): initial synthetic seed passed 4096/4096 payload bit
mutations, 880/880 single header-bit mutations, and all 4097/4097 truncation positions (including
full length), with no Rust panics and matching scalar-C acceptance. This finite campaign is not
an exhaustive malformed-stream proof.

Cross-target compile check: `just check-target wasm32-unknown-unknown` passes with default features
disabled. Actual WASI execution under Wasmtime also passes 38/38 exported C-oracle fixtures,
including encoder bytes, decoder pixels, proxy/MSB modes and strided padding. `just wasm-fixtures`
exports the native-C fixtures to external storage; `just wasm-gate` builds and runs the standalone
runner without linking the native oracle into WASM.

Linear output scaling uses dispatched kernels with C's i32 offset addition followed by i64
rounding. The C-kernel gate includes i32 boundary values to distinguish those two widths.

Additional ISA execution: Intel SDE 10.13.1, Sapphire Rapids emulation, passes 16 effective
permutations of the actual C-kernel differential gate. This covers the generated AVX-512 tiers
under emulation; the local CPU has AVX2 and no AVX-512, so native AVX-512 execution is unmeasured.
SDE was obtained from [Intel's official download page](https://www.intel.com/content/www/us/en/download/684897/intel-software-development-emulator.html);
archive SHA256 `94e97d623fec54385686e1e7ba65ebc9941748c05ee451423948334892bf2b50`.
`just sde /path/to/sde64` reproduces the gate. `just wasm-simd` builds with
`-C target-feature=+simd128` and passes 38/38 real-C fixture cells under Wasmtime.

The C oracle allocates decode planes using `decoder_init` geometry. The faster frame scanner
reports full-size Sd planes even for subsampled components; decoder initialization replaces
those dimensions with the sampled Pi geometry. Using scan geometry produced a harness stride/size
difference rather than a product reconstruction difference. Stream length still comes from the scan.

Reproduced oracle blockers (identical generated streams on x86 and ARM):

| Case | Stream bytes | FNV-1a64 | ARM scalar-repeat first differing byte |
|---|---:|---|---:|
| rctfb-sd1-d8 | 12182 | `5e0eb352306b4f18` | plane 0, 2130: 0 → 255 |
| rctfb-sd1-d10 | 12182 | `56afa27883a42820` | plane 0, 4264: 255 → 117 |
| rctfb-sd1-d12 | 12182 | `417a5c0b00813c50` | plane 0, 4260: 0 → 255 |
| tetrixfb-sd1-d8 | 16054 | `f0ea13dd0f500ca3` | plane 0, 2059: 0 → 255 |

Odd-height counterparts initialize the final row and pass exact identity. The nondeterminism
is an upstream-oracle limit, not a waived tolerance or permission to substitute a different transform.

Complete frame paths under Sapphire Rapids emulation also pass 1488/1488 matrix cells, with
192 agreeing rejections out of 1680 selected. `just sde-identity /path/to/sde64 matrix` partitions
the unchanged cells into 28 verified disjoint process groups to avoid SDE's cumulative thread limit.
The completed run reported `rc=0 221s | peak-RSS 0.23GiB | min-avail 26981MiB | peak-load 2.66`.
Interrupted debug/thread-limit runs were retained as incomplete logs and are excluded from these counts.

The all-cases selector keeps all four known-undefined tails classified as oracle-blocked even
when a particular pair of C calls happens to coincide. It still runs exact comparisons and
records mismatches. A lucky allocation pattern cannot promote an undefined case to stable identity.

The AVX-512 emulated entropy/rate-control knob suite also passes 1404/1404 valid cells, with
36 agreeing rejections out of 1440 selected, across 36 disjoint shards. Command: `just sde-identity
/path/to/sde64 knobs`. Wrapper: `rc=0 179s | peak-RSS 0.22GiB | min-avail 26864MiB | peak-load 1.52`.
