# C to Rust port map

Reference: [SVT-JPEG-XS](https://github.com/OpenVisualCloud/SVT-JPEG-XS) commit
`01bc7cc7123d2e4a3e330632fabec873f3cee62b` (0.10.0), BSD-2-Clause-Patent.
The product crate forbids unsafe code. `zenjpegxs-cref` is test-only and unpublished.

## Deterministic oracle revision

The current oracle is the pinned base **plus**
[the three explicit reconstruction patches](reference/patches/README.md). The build applies them
with zero fuzz to an isolated source copy; the pristine 686-blob reference remains unchanged.
The patch and Rust copy `min(precinct_height, height - first_row)` rows for each Sd precinct.
This reconstructs the full last precinct when its height divides evenly, instead of leaving
uninitialized C rows or substituting zero-valued samples.

Upstream `main` was checked on 2026-11-06 at
[`4d7e116c`](https://github.com/OpenVisualCloud/SVT-JPEG-XS/blob/4d7e116c3ef259529a0917060e5b113834ed4894/Source/Lib/Decoder/Codec/Decoder.c)
and still contains the faulty copy count. Its recent coefficient-buffer calloc change does
not initialize this separate colour-transform buffer or correct the missing copy.

The expanded special gate passes **200/200** valid streams and two agreeing rejections on x86 and native ARM,
with no oracle blockers. The earlier 128/128 native ARM gate used patch 0001 only. It includes all four formerly undefined cases by
default, repeated scalar/all-CPU C calls, full and partial final precincts at V0/V1/V2,
quadratic/extended NLT, both Star-Tetrix CFA layouts and Cf variants,
10/12-bit whole-frame output, RCT fallback, Sd subsampling, multiple precinct columns, proxies,
MSB requests, strided padding, and Rust workers 1/4 against C scalar/one-worker and all-CPU/eight-worker.
Whole-frame C colour-transform output stays LSB-aligned regardless of the MSB request; the Rust
port preserves that path-specific behavior. WGT entries are compacted over existing bands,
whereas the internal global-band table contains holes.

Encoder slices run in a retained worker pool over disjoint fixed output windows with persistent DWT contexts.
Decoder unpacking writes and dequantizes directly into disjoint coefficient chunks;
precinct prediction metadata retains separate reusable storage. Reconstruction divides output rows by slice,
accounting for the IDWT delay of one row at V1 and three at V2. RCT components stay coupled within each
job; independent components reconstruct in separate jobs.
Whole-frame colour transforms retain their serial path. WASI and no_std use one worker.
The draft packet API releases compressed slices and reconstructs caller-owned
strided row strips before frame completion. Encoder input still requires complete
borrowed frame planes. Whole-frame colour-transform paths release their rows on
the final packet. See the [video streaming assessment](docs/VIDEO-STREAMING.md)
for the measured pipeline gap and remaining capture/framework qualification.
The oracle is CMake Release/NDEBUG with JPEGXS_LTO=OFF and `-fwrapv` for
the existing signed-wrapping edge contract. The latter was made explicit on
2026-11-10 after Apple Clang exposed signed-overflow optimization differences;
see [platform validation](docs/PLATFORM-VALIDATION-2026-11-10.md). All 686 reference blobs match the pinned Git tree.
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
| Decoder/Codec/DecThreadInit.c, DecThreadSlice.c, DecThreadFinal.c, DecThreads.c | decoder | Frame/slice ordering translated; retained unpacking and disjoint row reconstruction implemented |
| Decoder/Codec/UnpackShared.c | unpack | Scalar unary path; C run placeholder does no decoding |
| Encoder/Codec/EncHandle.c | encoder | Configuration, headers and slice allocation translated |
| Encoder/Codec/WeightTable.c | weights, weight_tables | Exact initializers plus recalculation translated |
| Encoder/Codec/ProfileLevel.c | profile | Translated |
| Encoder/Codec/PiEnc.c | pi_enc | Translated |
| Encoder/Codec/PrecinctEnc.c | rc | Owned precinct/band state translated |
| Encoder/Codec/RateControl.c, BinarySearch.c | rc, binary_search | Release search/cache traversal retained; exact per-line histograms cache all GTLI costs |
| Encoder/Codec/Dwt.c, DwtInput.c, NltEnc.c, MctEnc.c | dwt, kernels | Precinct transforms translated; 13-line RCT ring implemented |
| Encoder/Codec/GcStageProcess.c | dwt | Scaling, transforms and GCLI/significance translated; buffer flow needs differential evidence |
| Encoder/Codec/DwtStageProcess.c | encoder, dwt | Dedicated persistent component arenas retain C V1 three-row rotation and V2 scratch offsets/swaps; profile/reuse gate passes |
| Encoder/Codec/Quant.c, QuantStageProcess.c | quant, pack | Translated |
| Encoder/Codec/PackPrecinct.c, PackIn.c, PackOut.c | pack, encoder | Translated |
| Encoder/Codec/PackStageProcess.c, PreRcStageProcess.c | encoder, rc | Rate allocation/packing translated; retained encoder slice workers implemented |
| Encoder/Codec/FinalStageProcess.c | encoder | Real lossless size, EOC and Lcod compaction translated |
| Encoder/Codec/InitStageProcess.c, PictureControlSet.c | encoder | Owned frame lifecycle; no C queue ABI |
| Common/Codec/ImageBuffer.c | types | Caller-owned strided views |
| Common/Codec/ProfileLevelNames.c, SvtLog.c, SvtUtility.c | facade / integer helpers | C logging and allocation ABI not part of product |
| Common/Codec/Threads/*.c | Rust ownership / retained worker pool | C thread/queue wrappers not shipped |
| Common/Codec/common_dsp_rtcd.c, Decoder/Codec/decoder_dsp_rtcd.c, Encoder/Codec/encoder_dsp_rtcd.c | kernels | attune dispatch; x86 tier gate passes |
| Decoder/ASM_*, Encoder/ASM_*, Common/ASM_* | kernels | Generic magetypes kernels; x86 and native NEON gates pass; AVX-512 executes under SDE |

## Bit-exact constraints

Release oracle uses NDEBUG: its debug rate-control cache reset is excluded. Cache index changes and
cache-hit `continue` are preserved. Coefficients remain sign-magnitude u16 through entropy coding,
then signed i16 through inverse lifting. GCLI inverse quantization uses signed int8 interpretation.
Packet windows drop writes beyond their end while advancing the writer position. Reconstruction
uses the non-synchronized slice path and separate overlap state, including its recalculation functions.
Whole-frame colour transforms retain the explicitly corrected Sd tail extent. Non-Cpih Sd output
also reconstructs every row through the explicit second C patch and the matching Rust correction.
Those two patches restore unwritten rows; they do not substitute zero-valued samples.
Explicit patch 0003 separately corrects reconstruction when the first slice's
actual precinct count is smaller than its nominal capacity; both Rust schedules
use the same actual-count check.

The [patched-oracle validation record](docs/VALIDATION-SD-TAIL-2026-11-06.md) records current results.
The [original validation record](docs/VALIDATION-2026-11-06.md) preserves historical pristine-oracle
measurements and the original blocker evidence, with external log locations and hashes.

## Commands and evidence

The [decoder inner-loop record](benchmarks/inner_loops_2026-11-07.md) covers
the final C-style bitplane/scaling/horizontal-wavelet changes and their native
x86/ARM, WASI and emulated AVX-512 refresh. Its timing scope is four photo cells.
The later [current C/Rust comparison](benchmarks/current_vs_c_2026-11-07.md)
refreshes the full 468-cell timing grid with the same final decoder binary.

`just check`, `just fmt`, `just clippy`. `just identity smoke`, `just identity matrix`, `just identity knobs`, `just verify-reference`.
`cargo check --workspace` and the identity gates below pass; counts cover enumerated inputs.

### Upstream test-suite reuse

The complete upstream GoogleTest suite has not been redirected to Rust. The
retained native x86 audit maps 12332 of the original 12385 registered C cases to
passing Rust counterparts, with matching parameters and dispatch receipts. The
53 C ABI/allocator, transport, logging, application-formatting and framework
contracts run as individually approved mandatory C controls. All 43 disabled cases have passing native x86
Rust bindings, including the 38 repeated wavelet pixel assertions.
The full run and focused supplements retain their separate source identities.
The final strict native rerun passes all 4923 selected tests (4870 Rust and 53 C
controls), with no skips or failures, after the allocation-error fixes. All 48
selected post-fix memory checks and both original fuzz replays pass Valgrind;
the i686 runtime passes 38 C byte/pixel fixture sets through `cross`.
The [coverage gate](docs/UPSTREAM-COVERAGE-PARITY.md) owns current scope and
missing assertions; [the initial adapter record](docs/UPSTREAM-TESTS.md)
preserves the earlier 45-case native x86/ARM and Memcheck result.

Historical full C/C++ native and Memcheck runs exercise C only. The separate
`zenjpegxs-cref` oracle still builds with `BUILD_TESTING=OFF`; its Rust kernel
and frame differential gates remain distinct evidence. Upstream CLI conformance
scripts still have incomplete external video-fixture coverage. The packet adapter now
invokes product incremental slice reconstruction; all 35 selected original
packet/decoder controls pass, including under Valgrind. Their separate receipt
is [streaming_packet_assertions_2026-11-08.json](benchmarks/streaming_packet_assertions_2026-11-08.json).
This focused run does not refresh the preceding full native ledger.

## Original identity suites (2026-11-06, pristine oracle)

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
under emulation; the original local CPU had AVX2 and no AVX-512. On 2026-11-08,
r7900x additionally passes all 45 adapted upstream cases and 16 product unit tests
with AVX-512 generation enabled on native hardware. This is not a full native
AVX-512 frame/performance matrix refresh.
SDE was obtained from [Intel's official download page](https://www.intel.com/content/www/us/en/download/684897/intel-software-development-emulator.html);
archive SHA256 `94e97d623fec54385686e1e7ba65ebc9941748c05ee451423948334892bf2b50`.
`just sde /path/to/sde64` reproduces the gate. `just wasm-simd` builds with
`-C target-feature=+simd128` and passes 38/38 real-C fixture cells under Wasmtime.

The C oracle allocates decode planes using `decoder_init` geometry. The faster frame scanner
reports full-size Sd planes even for subsampled components; decoder initialization replaces
those dimensions with the sampled Pi geometry. Using scan geometry produced a harness stride/size
difference rather than a product reconstruction difference. Stream length still comes from the scan.

## Historical pristine-oracle blockers (resolved locally by 71d0b4dd)

The following identical streams reproduced the upstream copy-count bug on x86 and ARM before
the explicit patch. These are historical observations, not current patched-oracle failures:

| Case | Stream bytes | FNV-1a64 | ARM scalar-repeat first differing byte |
|---|---:|---|---:|
| rctfb-sd1-d8 | 12182 | `5e0eb352306b4f18` | plane 0, 2130: 0 → 255 |
| rctfb-sd1-d10 | 12182 | `56afa27883a42820` | plane 0, 4264: 255 → 117 |
| rctfb-sd1-d12 | 12182 | `417a5c0b00813c50` | plane 0, 4260: 0 → 255 |
| tetrixfb-sd1-d8 | 16054 | `f0ea13dd0f500ca3` | plane 0, 2059: 0 → 255 |

Odd-height counterparts already initialized the final row and passed identity. The correction
now reconstructs exact-multiple tails too. No tolerance or lenient pixel comparison was introduced.

Complete frame paths under Sapphire Rapids emulation also pass 1488/1488 matrix cells, with
192 agreeing rejections out of 1680 selected. `just sde-identity /path/to/sde64 matrix` partitions
the unchanged cells into 28 verified disjoint process groups to avoid SDE's cumulative thread limit.
The completed run reported `rc=0 221s | peak-RSS 0.23GiB | min-avail 26981MiB | peak-load 2.66`.
Interrupted debug/thread-limit runs were retained as incomplete logs and are excluded from these counts.

Before 71d0b4dd the all-cases selector deliberately classified the four undefined tails as blockers,
even on coincidentally equal calls. After the explicit C/Rust correction, `just special` and
`just special all` both run every special case with exact comparisons and no exclusions.

The AVX-512 emulated entropy/rate-control knob suite also passes 1404/1404 valid cells, with
36 agreeing rejections out of 1440 selected, across 36 disjoint shards. Command: `just sde-identity
/path/to/sde64 knobs`. Wrapper: `rc=0 179s | peak-RSS 0.22GiB | min-avail 26864MiB | peak-load 1.52`.

## Verification after the Sd-tail correction

On source 71d0b4dd, `just special all` passes 128/128 valid cells plus 2 agreeing rejections on
x86 and native ARM. C scalar/one-thread and all-CPU/eight-thread outputs, repeated C calls,
Rust one/four workers, both MSB requests and all allocated padding agree.
`just identity matrix` passes 1488/1488 valid cells with 192 agreeing rejections. Workspace tests
and clippy pass. See the current validation record for WASI, no_std and kernel execution checks.

## Follow-up memory checks

[The memory-check record](docs/VALIDATION-MEMCHECK-2026-11-06.md) covers the second Sd correction,
the upstream fork, and the full unit-suite and special-stream Memcheck runs. `just memcheck-special
<new-log-directory>` runs the real Rust differential test executable and its patched C oracle under
Valgrind, preserving all logs and failing on memory errors or definite/indirect leaks.
