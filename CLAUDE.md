# zenjpegxs project instructions

Read README.md, PORTING.md and justfile before changing the port.
The product is safe Rust (`forbid(unsafe_code)`). C reference use belongs only in the
test oracle crate and upstream fixture harness. Raw-pointer Rust exports belong
only in the unpublished test-only FFI crate.
Keep `reference/SVT-JPEG-XS` read-only. The oracle is base
01bc7cc7123d2e4a3e330632fabec873f3cee62b plus the explicit patches in reference/patches,
built with CMake Release/NDEBUG in an isolated Cargo OUT_DIR copy. Never silently patch the pristine tree.
Preserve integer widths, quantization rounding, band cache state, buffer layouts and slice-boundary recalculation.
Whole-frame encoder byte identity and decoder pixel identity decide parity; a compilation is not that evidence.
Do not weaken an existing gate to make the port pass. Enumerate missing coverage before reporting passing cells.

## Known Bugs / incomplete translation

Resolved on the API-review branch, 2026-11-10: the new shared adapter could
continue requesting rows after cancellation inside sink begin, label externally
specified narrow RGB as full range, and attach a grayscale ICC to RGB samples.
Failing-first controls now preserve the original timeout, retain signal range
and refuse incompatible source color before native decoding. Controlled decode
suspends before reconstruction/sink effects and accounts retained compressed
copies; native workspace accounting and full progress reporting remain open.
See docs/SHARED-CODEC-API.md and benchmarks/shared_contracts_2026-11-10.json.


Resolved on the API-review branch, 2026-11-10: wide V0 sign-coded packets could
truncate short length fields, producing an undecodable frame. Encoder admission
now selects long fields before rate allocation; packing rejects unrepresentable
packet/precinct lengths. The new 8192x4 strided RGB8 lossless control fails before
and passes with exact independent C-decoder pixels after the fix (b7c9217e).
The checked factory has independent profile/level admission; the explicit raw
native/CLI compatibility route retains its existing declaration behavior.

2026-11-10 API validation: the complete no-default-features libtest selection
cannot pass the existing packet-decoder batch-4 scenario: no_std normalizes the
worker budget to one and rows_for_packets(4) returns BadParameter. The normal
std workspace gate retains that assertion unchanged. The explicit no_std API
gate runs encode_tests, while no_std product compilation is checked separately.
Test-only std imports now allow these no_std tests to compile. This is not a
claim that every pre-existing libtest supports no_std execution.

Resolved 2026-11-10: CLI decoder replay could retry EOF indefinitely if its
source became empty after a completed frame. Restarting at the origin without
a complete frame now returns a clear error. The changing-file process regression
fails before the guard and passes afterward; completed pixels remain intact.

Resolved 2026-11-10: Apple Clang optimized a signed-overflowing scalar C
output-scaling edge differently from the existing wrapping Rust contract.
The test oracle and shims now compile with `-fwrapv`, included in the cache key.
The original i32-extreme assertion and product arithmetic are unchanged.
See docs/PLATFORM-VALIDATION-2026-11-10.md for the failing-before/passing-after
macOS result and native Windows runtime scope.

Resolved 2026-11-09: sharing Cargo target storage through different workspace paths
can reuse a CMake cache containing a stale absolute path. The C-oracle cache key
now includes the lexical OUT_DIR so relocated aliases get a separate build.
The existing source revisions and correction hashes remain part of that key.
Each C variant also gets its own static-library output directory, so switching
verified oracle revisions cannot reuse another variant's archive.

Independent interoperability (2026-11-09): published oxideav-jpegxs 0.0.9 rejects
all 133 default streams from our/SVT encoders in the measured matrix at
declaration validation. A later peer-only axis-order diagnostic resolves all
46 lossless disagreements: 133/133 declaration-neutral streams and 204/204
accepted diagnostic peer streams now match exactly. The published peer uses
the reverse joint 2D lifting order; the minimal integer witness reproduces it.
Our/SVT defaults separately violate profile precision/vertical limits in 49/133
checked streams. Do not change their byte-parity expectations without approval;
the initial proposal is an additive validated media policy. Both our/SVT
decoders reject all 213 published peer streams (Br=8 versus our Br=4 restriction).
Private diagnostics remain separate. Nikon HE/HE* vendor streams are unsupported;
ticoraw 0.2.0 passes all
13 public frozen CFA controls while our/SVT/OxideAV reject their strips.
See docs/INTEROPERABILITY.md and the pinned standalone test workspace.

The original OOMify suite exposed infallible encoder weight-table, header and
slice-size allocations, plus allocation handling in the private C adapter.
Product construction now returns OutOfMemory at those sites; the adapter
uses fallible session storage and catches C++ initialization allocation failures.
Its native application path avoids dispatch-test thread initialization before
the codec starts. All 14 original encoder/decoder configuration sweeps now pass,
checking 1218 injected Rust failures, alongside 21 product units and 33 original
Rust-bound fixtures. See benchmarks/upstream_oomify_2026-11-08.json. This does not
establish OOM behavior for every runtime/threaded configuration.

The private upstream fixture transport copies C descriptors. Some original
fixtures initialize only fields consumed by external C calls, leaving metadata
uninitialized when copied by the inlined adapter. Generated private fixtures now
initialize that metadata without changing active pixels or assertions. Native
x86 passes all 47 selected repeated/boundary cases, and Valgrind reports zero
errors in both original fuzz replays and 22 selected fixture cases. The current
native x86 coverage ledger maps 12332/12385 registered cases to Rust; 53
individually approved C infrastructure controls also pass, including on ARM
under Valgrind. Keep their counts separate. The packet adapter now invokes incremental Rust
slice reconstruction, with separate execution receipts. All 35 selected original
packet/decoder controls pass, including under Valgrind. The later complete
streaming native refresh passes 4870 Rust cases plus all 53 C controls, with
zero failures/skips; see benchmarks/upstream_streaming_native_2026-11-08.json. External video-fixture coverage remains open.

Adversarial public configuration exposed two arithmetic panics: usize row
strides could overflow required-length arithmetic, and oversized encoder
dimensions could overflow the rate-size product before dimension rejection.
Both have failing-before/passing-after regressions. Validation now shares its
checked row calculation with the private C boundary and rejects dimensions
before calculating the rate size; all 21 product unit tests pass on ARM.

Upstream's coefficient/output-size cases check rejection during decoder
construction, before frame storage is allocated. Rust previously deferred its
coefficient bound until decoding and omitted the construction-time output-byte
bound. Both exact upstream cases failed before the early validation change and
passed afterward. All 19 product unit tests and 255 selected upstream Rust
cases then passed on ARM; each upstream case records nine dispatch permutations.

The upstream VLC corruption assertion catches an early return in Rust's GCLI
reader: C finishes the row (including error-code-derived and significance-skipped
values) before rejecting, while preserving the original cursor and budget.
Rust now follows that row contract. All 18 product unit tests and all 16 selected
upstream VLC/bit-reader cases passed on ARM across nine dispatch permutations.
No upstream error/output assertion was relaxed.

The inverse upstream sweep exposes unwritten pixels when a first/only slice
contains at most two precincts but advertises a larger nominal capacity. Both
Rust schedules now use the actual count, as does explicit C oracle patch 0003.
A real-stream regression changes only PIH Hsl and checks against the ordinary
stream's C pixels. Rust and the old oracle both failed before correction; all
17 product unit tests passed after correction. The complete native ARM transform
selection then passed 4548/4548 across nine dispatch permutations, including all
3000 inverse grid points (1274 invalid geometries and 1726 pixel comparisons).

Upstream `TestBitstreamReadWrite.cc` exposed an incomplete `read_4_bits` port:
`BitReader::nibble` formerly handled only positions 0/4. It now retains those
fast paths and also handles positions 1–3/5–7 across byte boundaries. A Rust
regression checks values and cursor state at all eight starting positions,
including the reader's existing zero-padded end-of-buffer behavior.

The allocation sweep at 4059947b exposed late worker TLS/collector calls.
After complete pool startup and joined teardown, the frozen RGB8 sweep passes
468/468 configurations: all 1,872 Rust/C one-versus-ten-frame pairs add zero
calls, with C encoder-byte/decoder-pixel checks. The separate 468-cell timing
and input/artifact audit passes: Rust/C mean-based time ratios are 0.859 encode
and 1.463 decode. One-core large-image encoding and most decoding still favor C.
See benchmarks/optimization_2026-11-06.md for sources, scope and heap evidence.
Those 468-cell results predate the decoder inner-loop changes at bebb7e3c.
The newer same-directory, three-launch comparison covers four photo cells only:
Rust decode improves 1.201–1.746 times; C single-core controls vary substantially.
The four-cell allocation refresh adds zero calls across all 16 Rust/C pairs.
See benchmarks/inner_loops_2026-11-07.md; do not combine these cohorts or treat
the newer pilot as a full-grid refresh.
The subsequent current-codec timing run completes 468/468 with full byte/pixel,
artifact and input audits. Rust/C mean-based time ratios are 0.870 encode and
1.078 decode; one/four-core decode ratios are 1.033/1.124. All 132 native-size
decode cells favor C. Same-binary repeat controls retain timing variation.
See benchmarks/current_vs_c_2026-11-07.md for current timing; allocation scope
remains the separately documented sweeps above.

Ordinary smoke (38/38), matrix (1488/1488), knobs (1404/1404), geometry (728/728),
lossless (816/816), and expanded CPU profiles (1728/1728) pass their enumerated identity gates.
Configuration rejections are counted separately. The profile gate includes Rust decoder workers 1/4.
Encoder and decoder retain per-session worker pools; decoder slice jobs own disjoint output rows; WASI runtime fixtures pass 38/38. Bounded corruption and
x86 dispatch gates pass. Native ARM matrix (1488/1488) and kernel dispatch gates pass. LowCpu scratch layout now
follows C component-worker V1/V2 offsets and rotations, with changed/repeated frame checks.
The NLT/Star-Tetrix/Sd/multi-column gate passes 200/200 valid streams on x86 and native ARM,
with 2 agreeing rejections. The four former oracle-blocked whole-frame Cpih+Sd cases are now
ordinary strict identity cases. The C oracle and Rust both copy min(precinct_height, remaining_rows)
so an exact-multiple final precinct is fully reconstructed. Non-Cpih Sd output also scales every row, matching patch 0002. All special cases run by default.
The earlier 128/128 ARM run used patch 0001 only. The completed full C++ Memcheck sweep has
zero errors (12,386 passed; 22 skipped; 47 disabled). Fixed focused C++ checks pass 78/78 under
Memcheck and ASan/UBSan; the 200-case Rust/C stream gate also passes Memcheck. The follow-up
record owns source revisions and the small no-codec Rust-runtime allocation control.
Upstream main 4d7e116c was checked on 2026-11-06 and still contains the faulty zero-remainder copy.
Historical pristine-oracle evidence is retained; distinguish it from patched-oracle results.
The optimized source also passes all six native ARM identity suites, all three corruption gates,
864 row-boundary configurations, both 38-case WASI modes, and emulated matrix/knob/kernel gates.
Native AVX-512 now passes the 45 adapted upstream cases and 16 product unit tests
on r7900x; ARM passes the 45 adapted cases. This does not extend native AVX-512
coverage to every frame matrix or performance configuration. Native Windows
x86-64 and macOS ARM64 now pass the 38 external C fixture sets at workers 1/4;
see docs/PLATFORM-VALIDATION-2026-11-10.md for workspace results and limits.
See PORTING.md and docs/UPSTREAM-TESTS.md for the earlier gates.
