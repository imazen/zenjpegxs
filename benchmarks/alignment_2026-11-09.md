# Aligned transform storage and decoder bands

The candidate uses initialized Vec-backed 64-byte-aligned views, with fallible
allocation and safe slice ownership. DWT/IDWT scratch, RCT scratch and buffered/
packet coefficient storage use these views. Decoder band blocks round up to 32
u16 elements; the precinct stride therefore preserves each band's alignment.
Low-latency DWT slot bases round to 16 i32 elements. This follows the allocation
and band-layout portions of [SVT's alignment change](https://github.com/OpenVisualCloud/SVT-JPEG-XS/commit/67c9082ee713d649e645774a97994952aef6fa88).
Internal rows/subbands within each scratch slot retain their existing layout;
this is not a guarantee that every internal line starts on a cache line.

Two reversed-order 300-frame uniform-photo counter pairs on the Core Ultra 7
270K Plus use 4.631% / 4.492% fewer encoding cycles and 1.981% / 1.584% fewer
decoding cycles. Instructions increase 0.242% / 0.025%, respectively. Scope is
1024×768, 4 bpp, one worker on P-core 0, shared host, local builds with identical
compiler/lockfile, runtime dispatch, no native CPU flags. This is not a current
SVT-main comparison or a representative-corpus throughput claim.

[Encode counters](alignment_encode_counters_i270_2026-11-09.json) and
[decode counters](alignment_decode_counters_i270_2026-11-09.json) retain raw
values, commands, binary/stream hashes and artifact paths. Baseline is
`a360a4af6f6c`. Final binary is byte-identical to the initial measured candidate:
`82156bf95812dfa2ddae0bf619363c2a2250c4d01cbdc109db6e73b5be0e838a`.

Clippy and all 43 product units pass. New controls verify alignment and private
padding for lengths 0–257, prefix preservation/zero initialization across growth
and shrinkage, retained contents after overflow rejection, and every decoder
band's address for odd widths and horizontal chroma subsampling at all supported
vertical decomposition levels. Existing packet/buffered pixel controls remain.
The frame identity gates pass 38 smoke, 1404 option, 816 lossless and 1488 matrix
cells with the existing agreeing-rejection checks. no_std aarch64/i686/wasm32 and
optional AVX-512 checks pass. The [full upstream parity run](alignment_upstream_i270_2026-11-09.json) passes
4924/4924 selected executions: 4871 Rust-bound cases and 53 mandatory C controls,
with zero failures or skips. Its strict audit maps 12332/12385 original cases to
Rust and retains the other 53 as C infrastructure controls. All 16 paired frame-stage comparisons meet the existing quiet-load gate;
[frame results](alignment_frames_i270_2026-11-09.json) retain all 30 rounds in
each before/after window. Screen one-worker encoding improves 1.024× / 1.025×,
and photo four-worker decoding improves 1.092× / 1.043× across the two orders.
Other pairs include mixed changes (photo one-worker decoding 1.052× / 0.924×);
these two inputs do not establish a broad throughput result.

[Split-load and memory-stall counters](alignment_stalls_i270_2026-11-09.json)
show 74.707% / 74.867% fewer retired cache-line-split loads during decoding.
L2-wait stall cycles fall 23.188% / 6.066%; memory-wait stall changes have mixed
signs. These counters support the intended alignment effect without attributing
every cycle difference to memory stalls. The added counter pairs take 6 seconds
with peak RSS 0.03 GiB (min available 26155 MiB, peak load 1.62). The paired
frame run takes 44 seconds with peak RSS 0.14 GiB (min available 26059 MiB,
peak load 1.83).

The backing Vec initializes its elements explicitly. This does not adopt C's
later calloc zero-page allocation change. Fallible zeroed Box allocation remains
[nightly allocator_api](https://doc.rust-lang.org/alloc/boxed/struct.Box.html#method.try_new_zeroed_slice)
in the checked Rust 1.99.1 docs, and converting MaybeUninit storage has a separate
initialization contract. No allocator or zero-page performance claim is made.

```text
Initial build/clippy/42 units: rc=0 21s | peak-RSS 0.48GiB | min-avail 24381MiB | peak-load 2.28
Final build/clippy/43 units: rc=0 13s | peak-RSS 0.51GiB | min-avail 24453MiB | peak-load 2.53
Frame identity and portable checks: rc=0 17s | peak-RSS 0.29GiB | min-avail 24565MiB | peak-load 2.53
run-heavy: done rc=0 868s | peak-RSS 0.40GiB | min-avail 24128MiB | peak-load 3.05
```
