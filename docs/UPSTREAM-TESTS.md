# Running upstream fixtures against Rust

Full assertion parity remains unfinished; the live work inventory is in
[upstream coverage parity](UPSTREAM-COVERAGE-PARITY.md). New bindings exercise the
original forward/inverse frame grids and legacy 2D transforms. The initial
45-case baseline below covered selected cases in 10 of 33 top-level fixture
files; it was never a complete-suite result. C-only passes do not establish
Rust coverage. The upstream CLI conformance scripts and ISO edition 3 archive
also remain outside this gate.

The added Rust candidates use the original vectors, loop bounds and assertions:

| Upstream file | Rust cases | Coverage |
|---|---:|---|
| TestQuant.cc | 4 | Original five fixed expected-output arrays, unchanged padding/GCLIs |
| TestDequant.cc | 8 | Uniform/deadzone, original data patterns, lengths and truncation levels |
| TestDwtLine.cc | 1 | Horizontal coefficients and output sentinels |
| TestDwtVerticalLine.cc | 1 | All seven forward lifting kernels, widths 0–71 and sentinels |
| TestIdwtLine.cc | 4 | Both horizontal coefficient types; vertical edge/recalculation cases |
| TestNlt.cc | 6 | In-place narrowing, inverse signs, input scaling, MSB scaling |
| TestUnPack.cc | 1 | Original bitstream/data/budget/leftover-sign comparisons |
| TestDecoder.cc | 10 | Original valid/null/truncated/corrupted streams, fresh/reused decoders |
| TestReateControl.cc | 8 | Original binary-search trajectories and termination assertions |
| TestBitstreamReadWrite.cc | 2 | Fixed four-bit reader expectations and in-place bit updates |
| **Total** | **45** | Each added case asserts that it actually called Rust |

Counts are GoogleTest cases, not independent input counts. Parameterized cases
can repeat identical inputs. The decoder adapter retains the C frame scanner and
C decoder checks, and calls the actual Rust decoder with thread budgets of one/five. Its
original fixtures check statuses and state consistency; they do not establish
decoded pixel identity. Existing Rust/C frame identity gates own pixel coverage.
NULL/zero-length cases exercise the adapter's pointer-validation boundary.

## Build and apply

Fetch the pinned reference with `just reference`; verify it with
`just verify-reference`. On an eligible idle host:

```sh
just upstream-rust "$HOME/tmp/xs-upstream-new-run" avx512
```

Omit `avx512` for the ordinary feature set. The output directory must be new.
The recipe uses `run-heavy`, builds the unpublished `zenjpegxs-test-ffi`
static library, builds the original C++ suite with an external CMake overlay,
and runs `*Rust*`. No pristine reference source is edited. Binaries/libraries go
under the selected build directory. Logs, XML results, source/binary SHA-256
values, commands and progress are retained in the run directory. The exact
upstream base is `01bc7cc7123d2e4a3e330632fabec873f3cee62b`.

To exercise C controls too, use the third recipe argument as an explicit GoogleTest
filter. C-only passes do not count toward Rust coverage. To rerun a built binary:

```sh
just upstream-rust-test /absolute/path/to/SvtJpegxsUnitTests "$HOME/tmp/xs-rerun"
```

`just upstream-rust-checked "$HOME/tmp/xs-memcheck-new"` also runs the same
selection under Valgrind and requires the same number of Rust cases to execute.
Use the ordinary feature set for the x86 memory check, retaining native AVX-512
as its separate execution gate. ARM Valgrind 3.22 cannot execute an atomic load
used by the Rust worker pool on the tested build; that aborted run is not a
complete memory-check result.

The [C declarations](../tools/upstream-tests/rust-kernels.h) have an `extern "C"`
guard and document pointer lengths, aliasing and ownership. Add another candidate
with an overlay that includes the original fixture and passes an `xs_rust_*`
function to its existing runner. Hard-coded bodies are generated directly from
the pinned source, changing candidate bindings and test names while retaining
the assertions. The original C scalar implementations stay available as oracles.

## Boundary and source reuse

`zenjpegxs` still forbids unsafe code. The unpublished, non-default workspace
member `zenjpegxs-test-ffi` owns all raw-pointer conversion. Its build script reads
the product's module graph and compiles those actual source files, with
`forbid(unsafe_code)` on every implementation module. Kernel and frame exports
share that implementation; no separately maintained module graph or transcribed
math is used. Three functions
were made `pub(crate)` for this source reuse; no public codec API was added.

The adapter copies overlapping narrowing inputs before borrowing their output,
and gathers/scatters separate C IDWT rows into the codec's contiguous layout.
Opaque binary-search handles have C++ RAII ownership. Contract/assertion failures
fail the test process. Its copies, allocations and atomic coverage counter make
this a correctness adapter; use the existing persistent benchmarks for speed.

## Updating upstream tests

Stage the new immutable upstream revision in a separate source directory. Keep
the active reference and existing results intact while reviewing it:

```sh
just upstream-test-review /absolute/path/to/candidate FULL_40_DIGIT_SHA "$HOME/tmp/xs-proposed-lock.json"
diff -u tools/upstream-tests/upstream-tests.lock.json "$HOME/tmp/xs-proposed-lock.json"
python3 tools/verify-reference.py --online --reference /absolute/path/to/candidate --revision FULL_40_DIGIT_SHA --write-lock-candidate "$HOME/tmp/xs-proposed-tree.lock.json"
```

The proposed locks identify added, removed and changed files without changing
the active revision. Review fixture setup, helper bodies, assertions, parameter
grids, ISA conditions, build definitions and workflow matrices for each change.
The test/build lock covers 98 files; the complete reference blob lock covers 686.
Generators read original upstream
bodies, so assertion improvements flow into the next build rather than requiring
a second transcription. New test names still need exact ledger bindings.

After review, preserve the old reference directory, update
`reference/upstream-revision.txt` and both reviewed locks, fetch and verify the new pristine tree, and
review every explicit oracle patch against that revision. Replace the source
lock with the reviewed candidate. Updating the lock alone never establishes
coverage: regenerate the complete registered inventory, run the affected cases
and then `just upstream-parity` on eligible native hosts, followed by the memory
check. Changed goldens require the same review as new assertions. Missing
bindings, changed parameters, skipped candidates and absent Rust receipts fail
the strict gate.

## Finding

The original four-bit reader fixture caught an incomplete translation:
`BitReader::nibble` supported positions 0/4 but mishandled other starting bit
positions and byte crossings. The fix retains both aligned fast paths and adds
the general case. A Rust regression checks values and cursor state at all eight
positions, including the reader's existing zero-padded EOF behavior. Original
upstream expectations remain unchanged.

## Initial baseline validation, 2026-11-08

Product fix: `b19c5702`. Test ABI: `38a3acc6`. Fixture bindings: `177d5ac0`.
Run manifests retain source-file SHA-256 values, binary/library hashes and commands.

| Gate | Result |
|---|---|
| Native x86, AVX-512 generation enabled, Ryzen 9 7900X | 45/45 Rust cases pass |
| Native ARM64 | 45/45 Rust cases pass |
| Full native x86 C++ executable with Rust candidates | 12,385 pass: 45 Rust and 12,340 C-only; 2 C skips, 43 disabled C tests |
| x86 Valgrind 3.27.1, ordinary Rust features | 45/45 Rust cases pass; zero Memcheck errors; zero definite/indirect lost bytes |
| Product Rust unit tests, native x86 with AVX-512 | 16/16 pass, including the new reader regression |
| Product C-byte/pixel smoke identity gate | 38/38 pass |
| Workspace all-targets Clippy with AVX-512 | Passes with warnings denied |
| Pristine reference verification | 686/686 original blobs match the pinned Git tree |

All 45 Rust cases execute without skips. The two C-only skips are the original
four-component success fixtures with vertical decomposition greater than
horizontal, which the API rejects. The 43 disabled C tests remain unchanged.
The combined executable's C-only results do not expand the Rust coverage count.

Valgrind reports 4,608 bytes in two Crossbeam epoch `Local` allocations as
possibly lost, and 24,360 bytes still reachable; no suppressions are used. A
worker-only control, with no frames, codec math, C calls or FFI, reproduces the
same allocation stack: 9,216 possibly-lost bytes at **both 256 and 4,096 pools**,
with zero errors and zero definite/indirect losses. This is evidence of runtime
epoch-retention behavior; it is recorded separately from the buffer checks.
`just memcheck-pool-control <fresh-output> 4096` reproduces that control.

The successful x86 build/Memcheck wrapper reports:

```text
run-heavy: done rc=0 143s | peak-RSS 0.35GiB | min-avail 12767MiB | peak-load 2.22
```

This is the validation process peak, not a codec-only memory measurement.
The full native executable wrapper reports `rc=0`, 195 seconds, peak RSS
0.35 GiB, minimum available 12,944 MiB and peak load 2.61. The 4,096-pool control
reports `rc=0`, 8 seconds, peak RSS 0.08 GiB, minimum available 13,807 MiB and
peak load 2.75.

Raw logs, XML, immutable reference-tree response and source/binary manifests live
outside Git on i270 under `/mnt/v/output/zenjpegxs/upstream-tests-2026-11-08/`,
with an archive under `tower:/mnt/user/coefficient/output/zenjpegxs/upstream-tests-2026-11-08/`.
The ARM Valgrind attempt aborts with unsupported instruction `0xF8BFC109` in a
Rayon/Crossbeam atomic load; its zero-error summary is not a completed gate.
An earlier manually quoted Valgrind filter selected zero tests and is explicitly
marked invalid in the preserved artifacts; the successful x86 run uses structured
arguments and verifies that all 45 Rust cases actually execute under Memcheck.

## Current native ARM streaming refresh

The final GCLI/streaming source at `c4708334` passes the complete selected gate
on native AArch64: 4,870 Rust cases and all 53 mandatory C infrastructure controls,
zero failures/skips/disabled cases. Every Rust case records nine dispatch
permutations. The compiled ARM inventory has 4,260 mapped original cases plus
those 53 controls; the separate x86 inventory retains its 12,332 mappings.
These architecture-specific registration counts are not interchangeable.

The [receipt](../benchmarks/upstream_streaming_arm_2026-11-09.json) retains the
source/library/binary and complete XML/source-snapshot hashes. Every registered
ARM case has an accepted coverage disposition. External sample-pack assertions
remain a separate unresolved asset requirement.

```text
run-heavy: done rc=0 2617s | peak-RSS 0.35GiB | min-avail 26115MiB | peak-load 8.09
```

The subsequent original encoder fuzz replay under system Valgrind3.22 stops on
an unsupported instruction in the atomic-load path. That incomplete execution
is not a passing memory result; its failed logs remain preserved while a current
private Valgrind is qualified against the unchanged binary.
