# Reusable encoder output

The method approved on 2026-11-07 reuses the caller's frame buffers. The
geometry-free executor uses the same native body:

```rust
pub fn encode_into(
    &mut self,
    input: ImageRef<'_>,
    output: &mut EncodedFrame,
) -> Result<(), Error>
```

The existing `encode` method remains available and calls the same implementation.
The geometry-free executor takes an `ImageRef` with strided input and its
declaration. The explicitly fixed-shape `EncoderSession` retains the earlier
`PlanesRef` signature. `EncodedFrame` owns both output vectors; `default()`
creates empty reusable buffers. See the [migration guide](ENCODER-API.md).

The method grows capacities fallibly when needed and retains initialized storage
for reuse. Successful bytes and packet ranges have the same
contract as `encode`, including lossless compaction and slice packetization.
On error both lengths are zero, so a previous valid frame cannot be mistaken
for the failed output. Allocation failures return the existing `OutOfMemory`.

Typical use:

```rust
let mut output = encoder.encode(first_input)?;
for input in remaining_inputs {
    encoder.encode_into(input, &mut output)?;
    consume(&output);
}
```

The original `encode` method returns two newly owned vectors per frame. The
measured ordinary encoder therefore adds two allocation calls per frame, while
C's reusable-output API adds zero. Reusing the existing `EncodedFrame` removes
that ownership difference without changing the original method's signature.

## Verification

The shared method passed 1,154 RGB8/RGB12 configuration controls covering both
CPU profiles, one/four workers, all four rate modes, three sign modes, two
quantizers, three vertical predictors, slice packetization and selected lossless
cases. Each checks independent C encoder bytes across changed/repeated input,
dirty prefilled output, packet ranges and recovery from an invalid input view.
The ordinary 1,404/1,404 entropy/rate-control gate also passes on the shared body.

One-versus-ten-frame Heaptrack controls for the private method use a 1024×768
strided RGB8 integer-pattern fixture alternating two contents, with independent
C byte checks. They run the actual libtest executable, not the real-image
zenbench executable, and make no latency claim. The process is pinned to CPU 2
or CPUs 2–5 before Heaptrack starts:

| Preset | Cores | Whole-process allocation calls, 1 / 10 loop frames | Additional calls for 9 frames |
|---|---:|---:|---:|
| LowLatency + RCT | 1 | 1,223 / 1,223 | 0 |
| LowLatency + RCT | 4 | 2,734 / 2,734 | 0 |
| LowCpu, independent RGB | 1 | 24,268 / 24,268 | 0 |
| LowCpu, independent RGB | 4 | 24,353 / 24,353 | 0 |

Totals include libtest, generated input, two C oracle encodes and warmup. They
are not constructor-only counts. The large LowCpu initialization cost remains
an optimization target; exposing output reuse does not establish completion of
the broader allocation/locality/CPU objective. These prototype totals precede
the subsequent contiguous encoder storage changes; current cold counts and
real-image measurements are recorded separately in the optimization report.

Artifacts are under tower's
`/mnt/user/coefficient/output/zenjpegxs/optimization-2026-11-06/private-output-v3-*`.
The validator requires the exact test, one passed test, no failures/ignores, and a
recorded Heaptrack trace. An initial validator failed because a Heaptrack notice
interleaved with libtest's status line; that attempt remains separately labeled.
The corrected validator preserves all of the codec and test gates.


The final RGB8 allocation sweep at codec 89a2227d validates all 468 frozen
real-image configurations, both presets and one/four cores. All 1,872 paired
Rust/C reusable encoder/decoder controls add zero calls across nine extra
frames; each keeps the independent C byte/pixel checks. This covers the frozen
RGB8 grid, not every codec option. The original owned `encode` still returns
two owned vectors. See [the optimization record](../benchmarks/optimization_2026-11-06.md)
for exact source/binary identities and current memory scope.

The geometry-free job executor has a separate
[2026-11-10 allocation refresh](../benchmarks/encoder_api_2026-11-10.json):
all four RGB8 schedule/worker pairs add zero allocation calls across nine extra
frames after warmup, with independent C byte checks. This uses the extended
`profile-output-reuse` recipe with its explicit `job` API selector. Historical
cold totals above describe their original binaries and test harnesses.
