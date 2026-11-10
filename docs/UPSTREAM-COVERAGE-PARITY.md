# Upstream coverage parity

The streaming API review adds an incremental packet path to the private adapter.
The [focused packet receipt](../benchmarks/streaming_packet_assertions_2026-11-08.json)
passes 35/35 original upstream decoder/frame/packet cases, with seven dispatch
permutations and zero skips/failures. The three-frame child witness records three
completed frames and 12 actual slice decode calls. Compressed input is retained
only for the current header/slice; the adapter keeps completed pixels for C's
eventual `get_frame` ownership contract. Earlier complete-frame-reassembly
measurements below retain their own historical source identities.

The original short-Lcod assertion requires consuming exactly the declared size
and delivering an error frame when Lcod is shorter than its header. That private
C compatibility path does not claim successful reconstruction. Packet slice
execution is recorded separately from frame finalization; the gate requires the
incremental scope and nonnegative slice receipts, and the positive three-frame
witness requires at least three actual slice calls. All 22 evidence-gate tests
pass with the stronger receipts. This focused run does not replace the complete
unit ledger or establish video latency. Resource receipt:

```text
run-heavy: done rc=0 54s | peak-RSS 0.38GiB | min-avail 47423MiB | peak-load 2.27
```

The same frozen 35-case executable also passes Valgrind: all 13 process
summaries report zero errors and no definite/indirect loss. Possible-loss
reports remain visible (2352, 4656 or 6960 bytes per process); they are not
reported as zero leaks. The receipt retains each log hash. Resource receipt:

```text
run-heavy: done rc=0 324s | peak-RSS 0.22GiB | min-avail 48763MiB | peak-load 1.31
```

The target is every applicable upstream integration, sweep and unit assertion,
using its original goldens, parameter grids, bounds and expected results. The
registered unit ledger now accounts for all 12385 cases: 12332 passing Rust
mappings and 53 separately verified mandatory C controls. External integration
fixtures and platform execution remain incomplete. C controls never count as
Rust execution. The original 45-case adapter was only the starting point.

The source-included test ABI is unpublished and excluded from default workspace
members. It reuses the product module graph and forbids unsafe inside each
implementation module. Raw pointers belong only in the ABI boundary. New safe
test access uses a private custom cfg, never publicly exported codec internals.
The shipped encoder/decoder API remains independently reviewable.

`tools/upstream-tests/coverage.py` inventories the actual registered C cases from
the combined executable's XML, matches exact Rust counterparts and checks their
parameter values and execution status. Unknown upstream templates fail closed.
This ledger accounts for fixture/assertion parity, not Rust line coverage.

| Work | State |
|---|---|
| Entire registered upstream inventory and missing-case gate | Complete registry inventory and strict missing-proof gate implemented |
| Shared private module graph and internal stage access | Verified shared modules and private reconstruction access |
| Forward whole-frame DWT grids and both scheduling paths | 700/700 ARM cases pass across all 9 dispatch permutations |
| Inverse whole-frame DWT, NLT and colour-transform grids | 3000/3000 ARM grid cases pass across all 9 dispatch permutations |
| Legacy 2D DWT/IDWT and independent C reference comparisons | 848/848 ARM cases pass across all 9 dispatch permutations |
| Packing, VLC/GCLI, sign and conversion assertions | Passing bindings, including the actual Rust writer's sign nibble and reader's bounded word guard; C register representation remains an explicit control |
| Topology, proxy, profile/level, validation and header assertions | Topology/proxy tables and profile/level codec assertions pass; validation/header coverage partial |
| Encoder/decoder integration, lossless, MSB, alpha and packets | Passing bindings through real Rust sessions; the packet adapter uses product incremental slice reconstruction, with its focused gate reported separately |
| C transport, logging, application-only assertions | 53 individually approved mandatory C controls, separately reported; new or changed cases fail closed |
| Disabled timing/printing tests and existing skips | All 43 disabled cases have passing native x86 Rust bindings: 38 repeated IDWT pixel assertions, four dequantization diagnostics and one VLC print matrix; original repetition counts preserved |
| Upstream test-update detection and sync procedure | Locks cover 72 test files and 26 build/workflow files; all 686 reference blobs verified offline before/after execution; immutable candidate review documented |
| Clean public API review and cross-platform execution | Test FFI remains unpublished; output-reuse API reviewed separately; native Windows x86-64/macOS ARM64 fixture execution passes at workers 1/4; [platform scope](PLATFORM-VALIDATION-2026-11-10.md) distinguishes this from full upstream/platform qualification |

Every missing row must become a verified Rust assertion path or an individually
justified infrastructure distinction with equivalent observable API behavior
tested. No global family exemption is completion. At least every upstream
numerical/golden assertion must run against the actual Rust implementation;
replacing a kernel underneath C orchestration does not cover Rust orchestration.

The [initial transform binding measurements](../benchmarks/upstream_transform_bindings_2026-11-08.json)
record source hashes, commands/filters, binary identities and resource limits.
The focused ARM run passed 851/851 cases: 848 legacy transform cases plus three
inverse grid points. Each focused case records nine dispatch permutations and a
nonzero Rust call receipt. The earlier forward-only run passed 700/700 cases
before dispatch-permutation instrumentation was added. Neither result completes
the inverse grid or the remaining fixture families.

The inverse goldens exposed a short-first-slice reconstruction error: nominal
slice capacity exceeded two precincts while the actual first slice contained
only one or two. Both Rust reconstruction schedules now use the actual count.
A real-stream regression compares ordinary and enlarged-Hsl streams against C
and Rust at thread budgets one/four; all 17 native ARM product unit tests pass.
The C decoder had the same condition, corrected only in its explicitly patched
oracle copy. The pristine 686 upstream blobs remain unchanged.

The complete native ARM transform selection passed **4548/4548** with zero skips
or failures, and nine dispatch permutations recorded for every case: 700 forward
frame points, 3000 inverse frame points, 810 legacy 2D points and 38 IDWT53
points. Of the inverse points, 1274 are invalid geometries checked for explicit
C/Rust rejection agreement; the remaining 1726 run pixel comparisons. The 1800
points excluded by upstream's MCT helper include both valid and invalid geometry;
valid gray/chroma points now execute the independent C IDWT/NLT golden at Cpih=0.
The source snapshot, executable and static library are retained with the raw XML.
Resource receipt: `run-heavy: done rc=0 1764s | peak-RSS 0.32GiB | min-avail
27106MiB | peak-load 12.08`. This is a correctness run, not a speed benchmark.

The [additional binding measurements](../benchmarks/upstream_additional_bindings_2026-11-08.json)
record 121/121 further ARM cases passing with nine dispatch permutations each,
including all 18 lossless cases, every original topology/proxy table assertion,
and profile/level derivation and codec round trips. Seven evidence-gate tests
verify rejection of missing/invalid execution receipts, changed parameters,
failed/skipped candidates, changed existing goldens and a missing colour-transform
direction. The original C lossless allocation bounds and header probes remain
independent controls. The test-only blocking transport does not implement or
claim Rust asynchronous queues, OS waits, callbacks or backpressure.

The [alpha, format and VLC evidence](../benchmarks/upstream_alpha_format_vlc_2026-11-08.json)
adds 53 alpha/alignment/colour cases, two packed-row conversion cases and 16
VLC/bit-reader cases, each across nine dispatch permutations. The upstream
corruption assertion found a retained-GCLI-row mismatch on error; Rust now
finishes that row before rejecting without committing the cursor/budget. All
18 product unit tests pass after the correction. The two invalid geometries
skipped by the original alpha fixture additionally check real Rust rejection.

Against the original x86 registry, the retained native x86 audit maps **12332 of
12385 registered C cases** to passing Rust counterparts with matching
parameter values and dispatch receipts. **53 mandatory C controls** cover ten C
API/allocator cases, 23 wait-policy cases, 13 CLI cases, three logging cases, two
profile-name formatting cases and two framework samples. Their original
assertions also pass on ARM under Valgrind. The baseline full run and focused supplements retain distinct source
and binary identities; the audit is fixture/assertion evidence across those
runs. The strict `just upstream-parity` command includes all 53 original C
controls and accepts only passing Rust mappings or these exact approved controls.
Missing, failed, skipped, changed-parameter and new unclassified cases fail it.
This completes the registered unit disposition, not all external integration
coverage or Rust line coverage.

For malformed GCLI=20, GTLI=2 and all-ones input, scalar C and Rust return
`[65532,65532,65532,65532]`; packed C returns
`[65532,65533,65533,65533]`. The reviewed contract preserves scalar-C parity.
The coverage gate requires both the original corruption grid against scalar C
and a separate witness of the exact scalar/vector difference, with an explicit
contract annotation in the ledger. It does not claim equality with packed C on
this malformed input. Valid-stream pixel comparisons retain their exact contract.

`just upstream-rust-apps <output>` builds the unchanged upstream encoder and
decoder front ends around private Rust frame sessions, plus independent C codec
controls. The application receipts count actual encode/decode calls and record
the selected process-wide native, scalar or at-most-v3 dispatch. This Linux link
adapter is test infrastructure. Packet input is collected in a private safe
Rust buffer before invoking the actual frame decoder. Its application latency
output is not benchmark evidence, and this transport does not establish product
incremental reconstruction or asynchronous scheduling.

The [repeated-assertion and boundary receipts](../benchmarks/upstream_repeated_and_boundary_2026-11-08.json)
record 47/47 selected native x86 cases passing across seven dispatch permutations,
including all 38 disabled repeated wavelet assertions with their original repeat
counts. The original dequantization timing and VLC printing grids also execute;
their printed timings are not benchmark results. A separate ARM selection passes
20/20 parser/validation cases across nine permutations.

The application build also creates replay targets for the original C fuzz entry
points. Their bounded native self-tests reach 39 Rust encodes and 1576 Rust
decodes through the original configuration/proxy/alignment paths. The encoder
fixture's intentionally uninitialized pixels are initialized before Rust borrows
them; configuration bytes and limits remain unchanged. These are bounded replay
results, not coverage-guided fuzzing duration, and predate the packet-input
transport. Cloned C descriptors initialize unused metadata before the private
transport copies them; no original expected pixel or assertion changes.

The [packet transport receipts](../benchmarks/upstream_packet_transport_2026-11-08.json)
record all 47 selected native x86 API cases passing across
seven dispatch permutations, including the original partial-input, end-of-stream,
200-frame close and three-frame slice-warning assertions. Separate execution
receipts identify calls to the actual Rust decoder after reassembly; the
three-frame child process proves all three packet decodes through its result
pipe. The ledger rejects a frame-only receipt for that packet parameter.
All 47 also pass Valgrind with zero errors and no definite or indirect loss;
runtime thread/epoch possible-loss reports remain visible without suppressions.
Resource receipt: `rc=0 167s | peak-RSS 0.38GiB | min-avail 47245MiB |
peak-load 2.82`. This extends the private test bridge and adds no product API.
The updated original decoder fuzz replay reaches 1989 actual Rust frame calls,
including 413 after packet reassembly, and passes Valgrind with zero errors and
no definite/indirect loss. Its possible-loss total remains 4656 bytes, without
suppressions. Resource receipt: `rc=0 5s | peak-RSS 0.19GiB | min-avail
48342MiB | peak-load 1.45`. Thirteen evidence-gate regressions pass.

Valgrind 3.26.0 reports zero errors and no definite/indirect loss for both fuzz
replays and 22 selected fixture cases. Possible-loss totals are 6960 bytes for
encoder replay, 4656 for decoder replay and 48 for the fixture selection; the
encoder/decoder totals remain identical after four repeats. Stacks identify
runtime thread initialization and Crossbeam epoch storage; no suppression is
used. Resource receipt: `rc=0 54s | peak-RSS 0.31GiB | min-avail 47189MiB |
peak-load 2.73`.

The [individual C infrastructure distinctions](../tools/upstream-tests/c-control-distinctions.json)
were approved on 2026-11-08 as mandatory C controls. The 53 entries are
23 wait-policy/private-FIFO cases, 13 application parser cases, seven C allocator
cases, three ABI-version/null-object cases, three logger cases, two name-formatting
cases and two framework examples. All 53 original C assertions pass on ARM,
alongside the Rust empty-input constructor assertion, both ordinarily and under
Valgrind. The logger overlay changes only its scratch-path setup to use `TMPDIR`;
its eight-thread, 16000-message assertion remains intact. The
[control review receipt](../benchmarks/upstream_control_review_2026-11-08.json)
records source and binary identities. Resource receipt: `rc=0 64s | peak-RSS
0.32GiB | min-avail 26269MiB | peak-load 8.17`.

`just upstream-oomify <completed-app-build> <new-output>` runs the original
seven encoder/decoder allocation-failure configurations on both backends using
upstream's pinned OOMify revision. Only fixture cleanup is disabled; every
allocation-index loop and failure assertion remains unchanged. Binaries and
shared libraries are copied into the result directory to preserve their identity.
`just upstream-oomify-trace` diagnoses an individual recorded index with GDB.

The [allocation-failure receipt](../benchmarks/upstream_oomify_2026-11-08.json)
records all 14 Rust configurations passing, with 1218 injected failures, and
the independent C controls. It exposed infallible encoder weight/header/slice
allocation sites and private adapter initialization failures. Those sites now
return allocation errors. All 21 product unit tests and 33 selected original
fixtures pass afterward. The sweep does not cover every runtime/threaded
allocation. Resource receipt: `rc=0 17s | peak-RSS 0.03GiB | min-avail
27394MiB | peak-load 8.28`.

Source synchronization also tracks the original build and workflow matrices,
so a new upstream test mode cannot disappear merely because its fixture body
did not change. The complete source-only C tree is checked against its immutable
Git blob lock before building and after executing. Missing, changed and extra
files fail verification without requiring GitHub credentials. A staged source
tree can generate a proposed lock without changing the active reference pin.
All 22 evidence-gate regressions pass, including workflow drift, source changes,
unlisted files and staged-candidate isolation.

The [final native receipt](../benchmarks/upstream_final_native_2026-11-08.json)
reruns the complete strict gate after the allocation fixes: **4923/4923 selected
tests**, comprising 4870 Rust cases and all 53 C controls, with zero failures or
skips. Its registered ledger is **12332 Rust mappings + 53 C controls**. Every
Rust case records seven available hardware dispatch permutations on the tested
x86 host; compiling AVX-512 does not establish native AVX-512 execution there.
Resource receipt: `rc=0 1009s | peak-RSS 0.38GiB | min-avail 47956MiB |
peak-load 5.08`.

The same codec passes 48 selected fixture cases and both original fuzz replays
under Valgrind, with zero errors and no definite/indirect loss. Possible-loss
reports remain unsuppressed: the replay totals are 6912 bytes for encoder and
4608 for decoder; the fixture process reports 6960 bytes. Their stacks remain
runtime thread/epoch storage. The 48-case resource receipt is `rc=0 122s |
peak-RSS 0.34GiB | min-avail 48218MiB | peak-load 2.87`.
The i686 runtime also passes all 38 C byte/pixel fixture sets through `cross`.
Its wrapper RSS excludes the container workload; the report makes no container
peak-memory claim. Windows and macOS execution remain outside these results.

## Streaming codec refresh (2026-11-08)

The [complete strict native rerun](../benchmarks/upstream_streaming_native_2026-11-08.json)
after ordered packet APIs, parallel strip decode, VLC refills and caller-pool
reuse passes 4923/4923 selected tests: 4870 Rust cases and all 53 C controls,
with no failures or skips. The registered mapping remains 12332 Rust + 53 C
controls. This receipt covers the codec and upstream adapter, separately from
subsequent framework/container integration work. It preserves source/library/
executable identities, source-snapshot and XML hashes. Resource receipt:
`rc=0 1012s | peak-RSS 0.41GiB | min-avail 47759MiB | peak-load 2.22`.
