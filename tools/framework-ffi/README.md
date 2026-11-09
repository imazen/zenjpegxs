# Private framework frame ABI

Linux test/tool bridge for the pinned C SDK's FFmpeg, GStreamer and MTL clients.
Rust performs numerical encoding/decoding. The C SDK still supplies its ABI
headers, parameter defaults and allocation/configuration helpers. This bridge
is outside the codec's normal dependency graph.

`tools/build-framework-oracle.py` builds a private C SDK, the pinned/patched
FFmpeg frontend and `libzenjpegxs-framework.so`. Loading that library with
`LD_PRELOAD` directs the frontend's frame calls into the same Rust codec used
by the upstream assertion adapter. Original C fixture transport is reused;
`generate-transport.py` extracts the exact private frame ABI declarations so
kernel-only C types do not enter the bridge.

A dedicated worker owns each codec session. At most two frames can be
outstanding, including submitted, executing and returned-but-uncollected frames.
Nonblocking calls report an empty/full queue with the SDK queue status;
blocking calls wait on a condition variable. Availability callbacks run on the
session worker outside its queue mutex. Frame descriptors are copied; borrowed
pixel/bitstream buffers and callback contexts must remain valid until returned
or until `close` has joined the worker. Decoder end-of-stream drains submitted
frames before reporting completion.

This bridge accepts frame-mode clients. Slice packetization is rejected;
use the Rust ordered packet API for incremental delivery. It has not established
compatibility with every SDK infrastructure/invalid-object contract. Those
original controls retain their separately approved C coverage.

Set `XS_RUST_RECEIPT` to a fresh output filename to record completed Rust frame
calls. A process that executes no Rust frames writes no receipt, allowing plugin
scanner subprocesses to load the library without claiming codec execution.
The integration gate requires actual Rust calls and independently compares
bytes/pixels; a successful process exit alone is insufficient.
