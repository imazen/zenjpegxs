# Media sessions, control and encoding priorities

Read the [budget/job/session proposal](ENCODER-API-DESIGN.md) for the updated
public boundary. This document supplies the detailed control and streaming
requirements for its media/native adapters.

This document records the broader design. The
[shared integration guide](SHARED-CODEC-API.md) identifies the optional image jobs,
complete-frame sessions and controlled decode hooks implemented in the API review;
remaining names and mechanisms below are prospective. It follows the current zencodec-media session and Pulse
contracts inspected at zencodec commit 1fb997bb88e7405e6a315bf1f0b22f71e99be272.
The earlier packet API review has merged. New public adapter/control signatures
need their own API review. The [pixel and encoder contract review](PIXEL-AND-ENCODER-CONTRACTS.md)
records the paired dependency update, the incompatible pixel-only update, and
the native geometry-free config/job/input-binding refactor. The latter follows
the ownership split. The subsequent optional shared adapter adds tested generic
traits and control boundaries without changing native borrowed execution.

## Packet, callback and queue responsibilities

Use existing `VideoEncoder` and `VideoDecoder` sessions for frame ownership,
timestamps, duration, configuration epochs, drain/reset and backpressure.
Begin with one admitted queued frame/packet, with explicit byte and decoded
storage limits. `ReceivePending` must leave the offered input unchanged and
guarantee an available output. End-of-input is idempotent; drained EOS is stable.
Use the common fused wrappers so cancellation and errors have the same terminal
behavior as the rest of zencodec-media. A decoder resets explicitly; a failed
encoder needs a fresh operation. Color claims and per-plane precision travel
with the frame interpretation; the adapter must not infer RGB from an
untransformed three-component stream or silently convert samples.

Keep this adapter separate from the numeric core so the core's no_std path and
native borrowed buffers remain usable without the media stack. The dependency
cohort must be pinned and tested together while zencodec 0.2 is unpublished.

`VideoEncoder` produces coded-frame packets and `VideoDecoder` produces complete
owned frames. These traits do not expose partial reconstructed row strips.
Do not label each JPEG XS header/slice as an ordinary independently timed
container frame. Native ordered packets and row strips remain the path for
sub-frame delivery. A separate explicitly framed transport driver can use them;
the container adapter publishes when its complete coded frame is available.

Callbacks should drive the existing pull session and borrow each packet/strip
only during the callback. Copy into a bounded queue only when asynchronous
ownership is required. The callback must not execute under a queue lock. A
caller-owned worker/executor provides asynchronous operation; codec traits need
no hidden I/O thread or unbounded queue. Retained workers must join before
buffers are released on cancellation or teardown.

Use existing live mux/demux drivers with parser-minimum reads and explicit
fragment/cluster publication. `StagedEncode` intentionally withholds the whole
compressed sequence until completion and is unsuitable for this live route.
Blocking destination I/O needs its own deadline; a codec stop token cannot
interrupt an already-blocked external write.

The media packet payload currently has owned, shared and accounted storage.
These provide ownership/admission, not an established reusable-buffer return
protocol. Preserve the native borrowed-buffer route and measure adapter copies
and allocations before claiming the media path matches the C reusable API.

## One control protocol

Use `Option<&dyn how_far::Pulse>` on bounded work calls, with an optional
retained `SharedPulse` on an owned job. Pulse supplies progress and implements
`enough::Stop`; `StopOnly` adapts a cancellation/deadline policy when progress
is unwanted. A second cancellation flag or progress callback interface adds
conflicting lifecycle rules and is unnecessary. A missing per-call pulse must
not disable a retained job control or resource admission.

Add controlled counterparts to existing frame and packet methods so current
signatures and successful bytes stay stable. Proposed names include
`encode_into_with_pulse`, `decode_with_pulse` and controlled packet-session
construction. A distinct stopped error must retain `StopReason::Cancelled`
versus `TimedOut`, implement `AsStopReason`, and map to media cancellation
rather than malformed input. These are proposed additive APIs for review.

Check before allocation/work admission, at encoder precinct/rate-control
boundaries, between LowCpu prepass rows, at decoder entropy precinct boundaries,
and during reconstruction rows. Whole-frame Star-Tetrix loops also need row
checks. Checking only between frames or outside a large LowCpu prepass leaves
the important latency problem unsolved. Keep polling out of SIMD inner loops.
No maximum cancellation latency follows merely from adding checks: measure it
at the largest admitted geometry, slice height and worker count.

Report completed precincts, slices and reconstructed/delivered rows through
named child stages. Unknown-duration live streams need per-frame progress and
completed-frame counts, not an invented finite total or a clock-derived ETA.
Workers report through shareable child pulses; completed work may precede a
later failed frame. Successful frame completion is reported only after EOC and
required validation. Cancellation cannot retract already delivered strips.

Cancellation/error must leave the current frame unusable, clear reusable frame
output lengths, release queued owners and join active work. Reuse/reset starts
a new operation with a fresh control; it does not silently restart the failed
one. The unobserved/None path retains existing bytes and has its overhead
measured rather than assumed zero.

## Acceptance gates

- Preserve C encoder bytes, decoder pixels, all strided padding assertions and
  existing malformed-input contracts on the uncontrolled path.
- Exercise cancellation before first output, inside a prepass, entropy/rate
  control and reconstruction, with 1/4 workers and exact stopped reasons.
  Check joined teardown, no further reports after return, and valid reuse/reset.
- Exercise media `ReceivePending`, untouched rejected input, timestamps,
  durations, epoch changes, drain, stable EOS and terminal failures.
- Run demux -> native sessions -> mux through real open pipes, with stopped
  producers and consumers. Admit every queue/buffer before taking ownership.
- Measure first native packet/strip separately from complete media-frame output,
  steady allocations, peak RSS, cancellation tails and paced deadline misses.
  Retain all balanced C/Rust timing pairs, including misses.

## Encoding options in priority order

1. **Truthful profile/level policy.** Validate actual precision, decomposition,
   tools, geometry and rate before publishing a declared conformance point.
   Support an explicit unrestricted declaration or refuse an incompatible
   requested profile. Our current zero profile override means auto-selection,
   so it cannot explicitly select unrestricted. Keep the byte-identical SVT
   route until a deliberate compatibility decision; do not silently change
   its existing assertions. A strict media factory can be additive.
   Existing override fields already pass 45/45 regular 8/10/12-bit controls
   through the unmodified peer with exact C/Rust bytes and pixels; use that
   cohort as an initial adapter gate, without calling it full conformance.
2. **Expose existing useful controls through media configuration.** Rational
   target rate, LowLatency/LowCpu, slice height, worker budget, quantizer,
   lossless and sample alignment already exist. They matter more than adding
   another generic quality slider. No calibrated 0–100 quality mapping is
   established. Preserve rational targets and explicit fidelity claims.
3. **Standard raw-sensor encoding.** Forward Star-Tetrix plus NLT controls are
   useful for Bayer capture and sensor transfer characteristics. Qualify them
   with independent vectors and actual raw content. This does not implement
   Nikon vendor extensions.
4. **Grayscale and full 16-bit lossless.** Grayscale serves monochrome capture.
   Full 16-bit support needs coefficient headroom and the Br=5/MLS.16 path,
   alongside profile and entropy changes; raising the input validation ceiling
   alone is insufficient. Keep meaningful all-value and boundary tests.
5. **More encoder precinct columns and subline profiles when measured useful.**
   Evaluate wide-frame scheduling, packet size, memory and rate overhead.
   Multi-column syntax is not an RTP MTU or packet-loss recovery policy.

Arbitrary per-band gains, per-precinct Q/R arrays and a large family of encoder
entry points are lower priority without a measured application benefit. Reuse
the current rate-control machinery and configuration rather than duplicating it.
