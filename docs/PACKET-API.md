# Ordered packet API

This API is under review. Latency parity with C and the framework integrations
are still being validated; the earlier complete-frame measurements do not prove
these new paths.

`Encoder::packets(PlanesRef)` borrows an encoder and strided frame input for a
packet session. `PacketEncoder::next_packet()` returns the header, then one
slice at a time, including EOC in the final slice. The returned bytes borrow the
session until the next mutable call. Holding them applies backpressure. Dropping
the session cancels that frame and returns retained scratch to its encoder.
Output packet storage is reused on subsequent frames.

```rust
let mut packets = encoder.packets(input)?;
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
CBR codestreams into borrowed `PacketKind::Header` and `PacketKind::Slice`
units. The limit bounds a header/slice allocation, not the combined video size.
`feed(input)` returns the exact number of bytes consumed and stops at a ready
packet. Retain the unconsumed input, use `packet()` to read the unit, then call
`advance()` to release it. Feeding while a packet is held consumes zero bytes.
`finish()` rejects a truncated header, slice or frame; call it after releasing
the last ready packet. A malformed stream poisons this framer; construct a new
one to restart at a known frame boundary.

`PacketDecoder::new(header, config)` initializes from the header packet.
Before each `decode_packet(packet, output)`, `rows()` gives four global row
ranges. Provide strided strip buffers of those heights and `layout()`'s plane
widths, using U8 or U16 samples according to the decoded bit depth. The decoder
writes into these strips directly; it does not require a full output image.
The call returns true only after the final slice and EOC are validated.

After completion or an error, `start_frame(header)` reuses storage for a frame
with the same constant configuration. A configuration change returns
`ConfigChange`. Any slice error poisons the current frame, including rows already
delivered; consumers must mark that frame invalid. There is no promise that a
late error can retract previously consumed rows.

Line reconstruction retains coefficient storage for one slice and two previous
precincts. Whole-frame colour-transform paths retain frame coefficients and
return empty row ranges until their final packet, then deliver the whole output.
That mode distinction preserves the existing numerical paths. Decoder packet
calls currently execute synchronously on the calling thread; the frame API's
parallel schedule is separate. Lossless/variable-size packet framing is rejected,
matching the C SDK packet interface. Use the frame API for those streams.

The current controls compare encoder bytes and each delivered decoder strip
against the independent C oracle, including strided padding, changed/repeated
frames and aborted encoder sessions. Concatenated framing controls cover
one-byte and larger input chunks, held-output backpressure and every truncated
prefix of a three-frame stream. These are bounded correctness controls, not
proof of exhaustive malformed-stream behavior or end-to-end video deadlines.
