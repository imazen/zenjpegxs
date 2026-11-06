# C to Rust port map

Reference: [SVT-JPEG-XS](https://github.com/OpenVisualCloud/SVT-JPEG-XS) commit
`01bc7cc7123d2e4a3e330632fabec873f3cee62b` (0.10.0), BSD-2-Clause-Patent.
The product crate forbids unsafe code. `zenjpegxs-cref` is test-only and unpublished.

## Missing verification and implementation

The initial smoke matrix measured 37/38 combined identity cells passing. The 4:2:0 cell has matching encoder bytes and a decoder pixel mismatch. The harness checks C scalar vs all-CPU/many-thread results and strided output padding.
Exact LowCpu temporary scheduling remains to be checked against the reference on wider sampling/geometry combinations. Encoder slices now run in scoped workers with disjoint fixed output windows and persistent per-worker DWT contexts; the RCT prepass uses a 13-line ring with frame tags.
The C oracle is built with Release/NDEBUG, JPEGXS_LTO=OFF (GCC LTO objects are not readable by the Rust linker). All 686 reference blobs were verified against the pinned Git tree. The broad parameter matrix, hand-built Star-Tetrix/NLT/Sd/multi-column streams,
corrupted-stream fuzzing and tier parity are required gates. SWE-2 tuning starts after the harness
can report reproducible first divergence. No threshold or established expectation may be loosened.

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
| Decoder/Codec/DecThreadInit.c, DecThreadSlice.c, DecThreadFinal.c, DecThreads.c | decoder | Frame/slice ordering translated; decoder parallel scheduling incomplete |
| Decoder/Codec/UnpackShared.c | unpack | Scalar unary path; C run placeholder does no decoding |
| Encoder/Codec/EncHandle.c | encoder | Configuration, headers and slice allocation translated |
| Encoder/Codec/WeightTable.c | weights, weight_tables | Exact initializers plus recalculation translated |
| Encoder/Codec/ProfileLevel.c | profile | Translated |
| Encoder/Codec/PiEnc.c | pi_enc | Translated |
| Encoder/Codec/PrecinctEnc.c | rc | Owned precinct/band state translated |
| Encoder/Codec/RateControl.c, BinarySearch.c | rc, binary_search | Release search/cache traversal translated; direct cost sums replace LUT acceleration |
| Encoder/Codec/Dwt.c, DwtInput.c, NltEnc.c, MctEnc.c | dwt, kernels | Precinct transforms translated; 13-line RCT ring implemented |
| Encoder/Codec/GcStageProcess.c | dwt | Scaling, transforms and GCLI/significance translated; buffer flow needs differential evidence |
| Encoder/Codec/DwtStageProcess.c | encoder, dwt | Whole-frame scheduling present; geometry/slice suite passes both profiles, exact temporary-layout audit remains |
| Encoder/Codec/Quant.c, QuantStageProcess.c | quant, pack | Translated |
| Encoder/Codec/PackPrecinct.c, PackIn.c, PackOut.c | pack, encoder | Translated |
| Encoder/Codec/PackStageProcess.c, PreRcStageProcess.c | encoder, rc | Rate allocation/packing translated; encoder scoped slice workers implemented |
| Encoder/Codec/FinalStageProcess.c | encoder | Real lossless size, EOC and Lcod compaction translated |
| Encoder/Codec/InitStageProcess.c, PictureControlSet.c | encoder | Owned frame lifecycle; no C queue ABI |
| Common/Codec/ImageBuffer.c | types | Caller-owned strided views |
| Common/Codec/ProfileLevelNames.c, SvtLog.c, SvtUtility.c | facade / integer helpers | C logging and allocation ABI not part of product |
| Common/Codec/Threads/*.c | Rust ownership / scoped threads | C thread/queue wrappers not shipped |
| Common/Codec/common_dsp_rtcd.c, Decoder/Codec/decoder_dsp_rtcd.c, Encoder/Codec/encoder_dsp_rtcd.c | kernels | attune dispatch; tier gate not run |
| Decoder/ASM_*, Encoder/ASM_*, Common/ASM_* | kernels | Generic magetypes kernels; ISA-specific identity gate not run |

## Bit-exact constraints

Release oracle uses NDEBUG: its debug rate-control cache reset is excluded. Cache index changes and
cache-hit `continue` are preserved. Coefficients remain sign-magnitude u16 through entropy coding,
then signed i16 through inverse lifting. GCLI inverse quantization uses signed int8 interpretation.
Packet windows drop writes beyond their end while advancing the writer position. Reconstruction
uses the non-synchronized slice path and separate overlap state, including its recalculation functions.
Whole-frame colour transforms and non-Cpih Sd components follow their distinct C line-count behavior.

## Commands and evidence

`just check`, `just fmt`, `just clippy`. `just identity smoke`, `just identity matrix`, `just identity knobs`, `just verify-reference`.
Initial `cargo check --workspace` passed on 2026-11-06; no identity claim is made.

## Measured identity suites (2026-11-06)

- Smoke: 37/38; remaining failure is 4:2:0 decoder pixels (encoder bytes match).
- Entropy/rate-control knobs: 1440/1440.
- Geometry/slice/profile: 728/728 identity cells; 352 agreeing configuration rejections, reported separately.
- Lossless: 816/816 identity cells; 192 agreeing configuration rejections, reported separately.

Geometry and lossless runs compare Rust threads 1 and 4 and C scalar/one-thread vs all-CPU/eight-thread outputs.
Logs are produced by the just recipes. Counts describe these enumerated suites only, not every supported stream.

Kernel oracle gate: `just test` enables AVX-512 generation and uses archmage's process-wide token
permutation guard. On the initial x86 host it ran eight effective token permutations. Horizontal
DWT/IDWT, inverse vertical branches, forward predictors/updates, scaling, sign conversion, RCT and
quantization/dequantization match the actual exported C scalar symbols over the enumerated domains.
NEON and WASM execution still require their target hosts/runtimes; x86 permutation counts do not prove them.

Bounded corruption gate (`just corruption`): initial synthetic seed passed 1024/1024 payload bit
mutations, 880/880 single header-bit mutations, and all 4097/4097 truncation positions (including
full length), with no Rust panics and matching scalar-C acceptance. This finite campaign is not
an exhaustive malformed-stream proof.

Cross-target compile check: `just check-target wasm32-unknown-unknown` passes with default features
disabled. This confirms the no_std product build; WASM runtime identity remains unmeasured.
