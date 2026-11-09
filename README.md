# jpegxs

A safe Rust translation of [SVT-JPEG-XS](https://github.com/OpenVisualCloud/SVT-JPEG-XS), pinned to
`01bc7cc7123d2e4a3e330632fabec873f3cee62b` (0.10.0).

This is an unpublished port in progress. External SDK integration-fixture coverage and Windows/macOS
execution remain incomplete. The draft packet API supports incremental reconstruction;
encoder input still requires complete frame planes. See [PORTING.md](PORTING.md)
for the translation map and verification history.

The product crate forbids unsafe code and uses archmage/magetypes 0.9.31-beta.2 with attune dispatch.
The separate `zenjpegxs-cref` crate is reserved for the test-only C oracle.
An unpublished [C ABI adapter](docs/UPSTREAM-COVERAGE-PARITY.md) runs original upstream C++ fixtures
against the actual Rust implementation while preserving their assertions and goldens.

## Library use

The package and Rust import are named `jpegxs`. It remains unpublished.
`Encoder::encode_into` reuses caller-owned output; `PlanesRef` accepts strided rows.
The [encode example](rust/crates/zenjpegxs/examples/encode_rgb.rs) demonstrates
three borrowed planes with padded rows:

```rust
let mut frame = encoder.encode(planes)?;
encoder.encode_into(planes, &mut frame)?;
```

For incremental output and reconstruction, see the [packet API](docs/PACKET-API.md).

## Verification

The [upstream coverage record](docs/UPSTREAM-COVERAGE-PARITY.md) separates Rust execution from
C infrastructure controls. The latest native unit audit was verified on 2026-11-09; other dated controls retain their original scope:

| Gate | Result and scope |
|---|---|
| Registered upstream unit inventory | 12,332 Rust mappings + 53 individually approved, mandatory C controls = 12,385 cases accounted for; this is assertion parity, not line coverage |
| Latest strict native x86 rerun | 4,924/4,924 selected executions pass: 4,871 Rust-bound cases and 53 mandatory C controls; zero skips/failures ([receipt](benchmarks/alignment_upstream_i270_2026-11-09.json)) |
| Originally disabled cases | All 43 have passing Rust bindings; original repetition counts retained |
| Original allocation-failure sweep | 14/14 Rust encoder/decoder configurations pass, with 1,218 injected failures; exposed allocation-error handling was corrected |
| Post-fix Valgrind | 48 selected fixtures and both original bounded fuzz replays: zero errors or definite/indirect loss; possible-loss reports retained, no suppressions |
| Portable runtime fixtures | 38/38 C byte/pixel fixture sets pass under WASI and actual i686 execution through `cross` |
| Differential frame suites | Matrix 1,488/1,488; CPU profiles 1,728/1,728; coding knobs 1,404/1,404; geometry 728/728; lossless 816/816 |

The [earlier native receipt](benchmarks/upstream_final_native_2026-11-08.json) records source/binary
identities and resource logs. The [allocation-failure receipt](benchmarks/upstream_oomify_2026-11-08.json)
records its separate bounded sweep. These results do not establish every platform, malformed input
or allocation-failure configuration. Native AVX-512 verification covers a focused 45-case adapter
selection and 16 product units; it is not a full frame/performance matrix.

The test oracle uses the pinned C source plus [three explicit reconstruction corrections](reference/patches/README.md).
The expanded Sd special-stream gate passes 200/200 on x86 and native ARM.
Upstream update guards verify all 686 pristine source blobs offline before and after execution and
track 72 test files plus 26 build/workflow files. Unknown or changed cases fail the coverage gate;
the [sync procedure](docs/UPSTREAM-COVERAGE-PARITY.md) preserves upstream assertions.

## Performance and video latency

Builds require Rust 1.89 or newer. Check the library with
`cargo check --manifest-path rust/Cargo.toml -p jpegxs`.
Development `just` recipes accept a resource-limiting launcher through `RUN_HEAVY`
(default executable: `run-heavy`).
The C test oracle also requires CMake, Ninja, a C compiler, and `patch`.
The [post-0.10 optimization audit](docs/UPSTREAM-PERFORMANCE-ADOPTION.md) records adopted kernels, measured experiments and remaining work. i270 measurements distinguish qualified wall-clock results from shared-load counters.

The [performance protocol](benchmarks/README.md) compares persistent C and Rust frame calls on frozen real-image inputs.
The [i270 RGB8 comparison](benchmarks/i270_frame_calls_2026-11-09.md) checks all
468 configurations. Four-P-core rates on the largest prepared geometries are
**604.1 MP/s encode / 790.1 MP/s decode**, versus **357.5 / 621.8 MP/s** for
the corrected C 0.10 control. Those means use 68/72 and 70/72 fully quiet stages,
respectively; single-core calls remain slower. The report defines the input set,
qualification and pre-package-rename binary. Current upstream C, video deadlines
and transport latency are separate scopes.
The [earlier Ryzen comparison](benchmarks/current_vs_c_2026-11-07.md) remains
available with its original source, hardware and protocol.
The [CPU, allocation and causal profiles](benchmarks/profiling_2026-11-06.md) identify targets for optimization.
The [decoder inner-loop update](benchmarks/inner_loops_2026-11-07.md) records C-style
bitplane, scaling and inverse-wavelet loops, with a four-configuration timing refresh.
Use [`Encoder::encode_into`](docs/ENCODER-OUTPUT-REUSE.md) to reuse encoded bytes
and packet storage across frames.

The draft [ordered packet API](docs/PACKET-API.md) releases compressed slices
and reconstructs caller-owned strided row strips before frame completion.
The private adapter exercises this path in original C assertions.
Earlier changing-video measurements cover native 1080p 8-bit YUV422 at 60 Hz:
Rust missed 3 of 3,600 paced deadlines and C missed zero. Those measurements
predate the current kernel changes; frame-call results do not refresh sustained
streaming or transport latency. The [streaming assessment](docs/VIDEO-STREAMING.md)
records first-row timing, packet/pixel checks and the remaining latency gap.

The [container/framework controls](docs/FRAMEWORK-INTEGRATION.md) pass 22/22
format/depth configurations through the original FFmpeg 8.1 frontend with C and
Rust backends, checking encoded bytes, decoded pixels and MP4/Matroska/MPEG-TS
interoperability. These correctness results do not establish framework latency;
GStreamer also passes its nine advertised progressive YUV format/depth controls.
GStreamer interlaced controls, MTL progressive UDP loopback and immediate native
MP4/Matroska frame publication also pass their documented correctness gates.
Transport stalls and framework latency remain unqualified.

The [weakness and interoperability audit](docs/INTEROPERABILITY.md) records
actual tests against oxideav-jpegxs 0.0.9 and ticoraw 0.2.0. Triage identifies
OxideAV's integer 2D transform-order defect and a separate profile-signalling
defect in 49/133 of our/SVT defaults. Explicit profile/level controls pass 45/45
with unmodified OxideAV at 8/10/12-bit fixed rate. The
[media/control proposal](docs/MEDIA-CONTROL-DESIGN.md) covers sessions, bounded
queues, Pulse cancellation/progress and encoder priorities; it is not implemented yet.

## Licence

Code is available under AGPL-3.0-only or an Imazen commercial licence. Translated upstream code retains
the [BSD-2-Clause-Patent notice](LICENSE-UPSTREAM-BSD-2-Clause-Patent.md).
Public release requires a separate decision.

You are solely responsible for determining if your use of JPEG XS requires any additional licenses.
Imazen is not responsible for obtaining any such licenses, nor liable for any licensing fees due, in connection with your use of JPEG XS.
