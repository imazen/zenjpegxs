# Ordered packet API

The initial API review completed on 2026-11-10. Latency parity with C and
framework latency remain unqualified; the earlier complete-frame measurements
do not establish those results. See the [streaming assessment](VIDEO-STREAMING.md).

`Encoder::packets(ImageView)` borrows the native executor and the strided
image and returns its external frame context. Fixed-geometry reference
controls use `raw::EncoderSession::packets`. `PacketEncoder::next_packet()` returns the header, then one
slice at a time, including EOC in the final slice. The returned bytes borrow the
session until the next mutable call. Holding them applies backpressure. Dropping
the session cancels that frame and returns retained scratch to its encoder.
Output packet storage is reused on subsequent frames.

```rust
let (mut packets, context) = encoder.packets(input)?;
while let Some(bytes) = packets.next_packet()? {
    sink.write_all(bytes)?;
}
```

LowLatency releases the first slice without waiting for later slices. Further
work runs in bounded batches of at most one slice per configured worker.
LowCpu computes component transforms before its first slice, as its schedule
requires. Input currently consists of complete borrowed frame planes, matching
the C SDK's picture submission model; incremental row submission is separate.

`PacketFramer::new(max_packet_bytes)` splits arbitrarily chunked concatenated
codestreams into borrowed `PacketKind::Header` and `PacketKind::Slice`
units. The limit bounds a header/slice allocation, not the combined video size.
`feed(input)` returns the exact number of bytes consumed and stops at a ready
packet. Retain the unconsumed input, use `packet()` to read the unit, then call
`advance()` to release it. Feeding while a packet is held consumes zero bytes.
`finish()` rejects a truncated header, slice or frame; call it after releasing
the last ready packet. A malformed stream poisons this framer; construct a new
one to restart at a known frame boundary.
It also frames lossless streams and streams with unspecified Lcod, using the
declared precinct structure and EOC. These units can be collected for the frame
decoder when the C-compatible packet decoder rejects that coding mode. Marker
bytes inside comments are payload, not frame boundaries.

`PacketDecoder::new(header, config)` initializes from the header packet.
Before each `decode_packet(packet, output)`, `rows()` gives four global row
ranges. Provide one `PlaneViewMut` for each nonempty range, with the
width from `layout()`, the height of the range and the format from
`plane_format()`. Views may be in any order. The decoder writes directly
into the strips and preserves padding.
The call returns true only after the final slice and EOC are validated.

`rows_for_packets(n)` and `decode_packets(&packets, output)` handle consecutive
slice batches bounded by the configured worker budget. A caller can decode the
first slice immediately and use parallel batches afterward. Entropy jobs and
disjoint row reconstruction use the retained pool; a short tail does not change
its thread budget. Batch input and output are both borrowed only for that call.

After completion or an error, `start_frame(header)` reuses storage for a frame
with the same constant configuration. A configuration change returns
`ConfigChange`. Any slice error poisons the current frame, including rows already
delivered; consumers must mark that frame invalid. There is no promise that a
late error can retract previously consumed rows.

Line reconstruction retains coefficient storage for the active slice batch and
two previous precincts. Nominal Hsl cannot allocate more precincts than actually
exist in the frame. Header storage and transform arenas are reused across frames.
Whole-frame colour-transform paths retain frame coefficients and
return empty row ranges until their final packet, then deliver the whole output.
That mode distinction preserves the existing numerical paths. Single packet
calls execute on the calling thread; batches use the configured workers.
When invoked inside a Rayon pool whose size fits the configured maximum,
parallel work reuses that pool. A larger caller pool does not override the
codec worker limit. Outside a caller pool, sessions retain their own workers.
Lossless/variable-size packet decoding is rejected,
matching the C SDK packet interface. Use the frame API for those streams.

The current controls compare encoder bytes and each delivered decoder strip
against the independent C oracle, including strided padding, changed/repeated
frames and aborted encoder sessions. Concatenated framing controls cover
one-byte and larger input chunks, held-output backpressure and every truncated
prefix of a three-frame stream, plus lossless/unspecified-Lcod streams and
marker-like comment contents. Strip controls include 8/10/12/14-bit samples,
valid full/half/quarter proxies, both MSB modes, and one/four workers.
These are bounded correctness controls, not
proof of exhaustive malformed-stream behavior or end-to-end video deadlines.

The caller-pool change passes native x86 product/all-target checks, including
worker-budget, panic-recovery and joined teardown controls. Strict workspace
Clippy also passes. Resource receipts on Ryzen 9 5900XT:

```text
run-heavy: done rc=0 14s | peak-RSS 0.31GiB | min-avail 48366MiB | peak-load 1.91
run-heavy: done rc=0 1s | peak-RSS 0.14GiB | min-avail 49010MiB | peak-load 1.06
```

The streaming latency example retains separate runtime controls: session pools,
endpoint-scoped shared pools, per-call shared entry and cooperative queue waits.
The cooperative control uses a dedicated pool and a startup handshake before
allowing workers to run queued codec jobs while waiting inside a frame. Header
waits remain blocking to keep endpoint jobs from nesting. This is a bounded
application scheduling experiment, not a general asynchronous executor.
One-worker endpoint-scoped shared mode is refused because both endpoints could
occupy its only worker; the ordinary one-worker codec paths remain available.
All controls retain independent C packet/pixel assertions. Placement alone has
not closed the measured combined pipeline gap.
