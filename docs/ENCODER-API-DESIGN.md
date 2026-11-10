# Encoder API proposal: budgets, jobs and sessions

Design for review, not an implemented API inventory. The current native API and
its migration are described in [ENCODER-API.md](ENCODER-API.md). This proposal
keeps geometry out of reusable settings, preserves the numeric BPP names, and
replaces parallel execution/control contracts with the shared codec contracts.
The checked native budget/profile/level implementation is in the API-review
branch. Optional image/media trait adapters, controlled decode boundaries,
ordinary limits and cancellation are now implemented there; see the
[shared integration inventory](SHARED-CODEC-API.md). Native workspace accounting,
full progress reporting, broader metadata/policy contracts and additional coding
modes remain open. Prospective groups below are not an implementation inventory.

## Ownership and execution

```mermaid
flowchart LR
    C[EncoderConfig: reusable coding policy] --> J[EncodeJob: limits, Pulse, metadata]
    I[Canonical input declaration] --> P[Planning and admission]
    J --> P
    P --> E[Single-image executor]
    P --> V[Media video session]
    P --> N[Native borrowed session]
    E --> K[One coding core]
    V --> K
    N --> K
    K --> F[Complete coded frame]
    K --> S[Ordered header and slices]
    F --> M[Mux or frame consumer]
    S --> T[Sub-frame transport driver]
```

All routes use the same transforms, entropy coding and rate allocation. Adapters
change ownership and lifecycle, not pixels or coding algorithms.

| Boundary | Responsibility |
|---|---|
| `EncoderConfig` | Owned, cloneable, geometry-free coding policy; private fields and checked builders |
| `EncodeJob` | Own settings plus existing `ResourceLimits`, retained `SharedPulse`, metadata and policy |
| Planning/admission | Resolve the exact input declaration, budget, fidelity, conformance, resource bounds and supported route before native startup |
| Image executor | Implement the existing zencodec single-image protocol and its consuming encode lifecycle |
| Video session | Implement the existing zencodec-media frame ownership, send/receive, timing, drain and configuration-epoch contracts |
| Native session | Borrowed strided planes, retained output storage and ordered pull packets for no_std and specialized callers |

The current native retained `Encoder` and its `ImageRef` methods are not the
generic single-image trait implementation. Keep that retained behavior on an
explicit native/session route. Do not put an inherent `encode(ImageRef)` on the
same generic executor where it would shadow the trait's `encode(PixelSlice)`.
Likewise, the generic job's fallible `encoder()` must follow the shared trait.
The checked native job now validates static policy, but is not that trait adapter.

Prefer adapting the existing native types under a `native` namespace before
initial publication. Preserve root aliases during a deliberate migration if
needed. Fixed-shape construction remains available to integration code, but
applications need not specify geometry in their reusable settings.

## One authoritative output budget

The current implemented budget enum contains `Automatic`, `FixedBitsPerPixel`,
`FixedFrameBytes` and `Unconstrained` (lossless only). It deliberately omits a
maximum-size variant until its rate allocation works. The target shape below
shows the eventual extension, not a currently usable maximum-size setting:

```rust,ignore
#[non_exhaustive]
pub enum OutputBudget {
    Automatic,
    FixedBitsPerPixel(BitsPerPixel),
    FixedFrameBytes(u32),
    MaximumFrameBytes(u64),
    Unconstrained,
}
```

`BitsPerPixel` is a validated positive rational value. Keep the convenient names:

```rust,ignore
EncoderConfig::new().with_target_bits_per_pixel(4.0);
EncoderConfig::new().with_bpp(4.0); // identical alias
EncoderConfig::new().with_target_bits_per_pixel_ratio(5, 2);

// Implemented exact bytes and unconstrained lossless:
EncoderConfig::new().with_fixed_frame_bytes(65_536);
EncoderConfig::new().with_lossless(true).without_rate_target();
// Future, unavailable today:
EncoderConfig::new().with_max_frame_bytes(65_536);
```

The two floating-point setters retain their documented rounding to a millionth
of a bit. Exact ratios bypass that rounding. Each rate setter replaces the same
budget field; there are no competing float, numerator/denominator and byte
fields. Getters expose the selected policy, and planning exposes its resolved
byte budget for the actual input. Values must fit native codestream/allocation
bounds even though a shared byte-limit type can represent larger integers.

| Policy | Contract | Current support |
|---|---|---|
| Automatic | Default 4 bpp when quantization is permitted; unconstrained for an exact-lossless request | Implemented in the checked factory |
| Fixed BPP | Convert using the declared full-frame geometry, include headers and padding, produce the resolved size or fail | Native lossy path exists |
| Fixed frame bytes | Produce exactly that codestream size or fail | Implemented for lossy fixed-size output |
| Maximum frame bytes | Adjust permitted quantization to stay within the ceiling; avoid filling the whole ceiling merely to reach it | Not implemented |
| Unconstrained | Write the actual coded size without a rate target; retain all syntax/alignment requirements | Explicit policy, admitted only for lossless; lossy requests refuse |

Changing BPP into an upper-bound request would silently change its existing
meaning and is not part of the proposal. A maximum-size mode needs proper rate
allocation and packet/header lengths; removing zero bytes after encoding is not
an implementation. Output-buffer capacity and `max_output_bytes` are resource
bounds, not requests to retune compression.

## Fidelity is a separate obligation

Preserve `with_lossless(true)` as an exact-sample request. Resolve an automatic
budget only after the fidelity request is known. An explicitly selected budget
must not be silently erased by a later fidelity setter, or vice versa. Builder
order between these independent concerns must not change the contract.

Proposed admission rules:

| Fidelity and explicit budget | Result |
|---|---|
| Quantization permitted + fixed BPP | Existing lossy route |
| Exact lossless + automatic/unconstrained | Existing lossless route within qualified input/tool limits |
| Exact lossless + finite budget | Preserve exact samples or fail; never quantize to satisfy the budget. Refuse unsupported combinations until implemented and qualified |
| Quantization permitted + unconstrained | Independent future mode; no exact-pixel guarantee follows just from the lack of a rate target |
| Any fidelity + resource output limit | Enforce the limit or fail without substituting fidelity |

The checked factory now implements this stricter resolution. The explicit
native compatibility configuration still ignores BPP in lossless mode; its
existing C-parity controls remain separate and unchanged.

Use shared `Fidelity` for supported generic requests. Current shared lossy
fidelity targets describe calibrated metrics or a native quality scale; they do
not describe rate-driven JPEG XS quantization. Do not invent a quality number
from BPP to satisfy that interface. Until a real mapping is qualified, reject
required unsupported targets and report the unqualified target honestly. Any
shared extension goes through its own review rather than a local parallel enum.

## Coding policy groups

The common path stays short. Advanced controls are grouped, owned values rather
than additional positional arguments or a flat mutable copy of native headers.
Names below describe proposed groups, not promised signatures.

| Group | Holds / validates |
|---|---|
| Conformance | Auto or explicitly required profile/level/sublevel, an explicit unrestricted choice, capabilities and any frame-buffer constraints |
| Transforms | No colour transform or reversible RGB; future Bayer/CFA and nonlinear transforms with their actual parameters and input interpretation |
| Precision | Source precision/alignment from the input, coefficient precision and coding headroom; independent of a u16 storage container |
| Rate allocation | Existing precinct/slice distribution plus a future rate-buffer allowance in lines |
| Layout | Decomposition, slice height and future column geometry/decomposition suppression |
| Band weights | Native default; future PSNR, visual and validated explicit gains/priorities |
| Execution | Worker budget and LowLatency/LowCpu scheduling; these are not output-size or visual-quality promises |
| Prediction | Independent frames by default; future temporal coding restricted to a prepared video session |

Typed auto/unrestricted/required selectors replace magic zero/0xffff sentinels
on the strict path. Validate actual precision, decomposition, tools and budget
before publishing a profile declaration. Retain the existing explicit native
compatibility path until its output-contract migration is approved and tested.

Only add public settings once execution or a checked refusal is implemented.
Do not ship accepted-but-ignored setters or enum variants that appear usable.
Defaults must retain one authoritative policy per concern.

## Input and shared contracts

Use canonical zenpixels descriptors, sample encodings and strided plane views.
Use the existing `Frame`, `FrameInterpretation`, `FrameGeometry`, `MappedPlanes`
and timing types for video; do not flatten subsampled YUV into RGB `PixelSlice`.
The low-level borrowed `ImageRef` remains useful without the shared adapter.
Adapters must preserve plane order, depth/alignment, range, alpha and colour
claims. Required unsupported interpretation fails before coding, rather than
triggering an implicit conversion.

The pinned shared registry supports `ImageFormat::Custom`, and media supports
`CodecId::Other`. Use a shared JPEG XS format definition/identifier rather than
pretending the format is another codec or requiring a named enum variant first.
Register raw codestreams separately from containers where their capabilities
differ.

Use the existing `EncodeJob::plan_encode` / `EncodeDeclaration` contract for
single images and the canonical frame declaration for video admission. Shared
`EncodePlan` has input/timing/phase facts; it does not currently contain an exact
byte-budget field. Any codec-specific resolved details must be a clearly named
extension, not undocumented fields claimed to exist in the shared plan.

Planning may inspect declarations, not source pixels, and starts no workers or
image arenas. Verify sample-grid assertions during the admitted execution
before claiming exact fidelity. Reject impossible dimension, precision, rate,
profile and memory combinations before publishing headers.

## Jobs, control and errors

Retain the full `how_far::SharedPulse` on an owned job; use existing per-call
`Pulse` where the shared session contract supplies one. Do not downgrade it to
only a stop token. Use the shared limits, checked metadata/policy requests and
error categories. A required unsupported metadata carrier must be refused;
raw codestream output must not claim container-level metadata embedding.

Cancellation, timeout, unsupported policy, resource exhaustion, invalid input,
configuration change and inability to fit a budget are different failures.
Preserve useful context and the original stop reason. Failure/cancellation must
clear reusable output lengths, finish/join admitted work and leave the current
frame unusable. Partial packets already delivered cannot be retracted.
Failed declaration admission preserves a prior valid native session.

Check cancellation at bounded admission, row, precinct and slice boundaries.
A largest-geometry cancellation measurement is required before promising a
latency bound; worker counts and callback names alone do not establish one.

## Streaming and temporal state

There are three distinct facts to expose:

1. Input acquisition: the current encoder needs the complete borrowed frame.
2. Native delivery: header/slice packets can be pulled before frame completion;
   decoded row strips can be reconstructed before the final packet.
3. Media delivery: a standard media packet owns a complete coded frame with
   timing. It is not an independently timed native slice.

Keep native pull/backpressure for sub-frame transports. Generic whole-raster
planning must not advertise row-input streaming because packet output exists.
Adapters own bounded frame/packet queues with existing `SendStatus`/`Receive`
semantics; no hidden I/O thread or unbounded queue is required.

Temporal coding belongs in video sessions with explicit configuration epochs,
frame history and refresh policy. Rebuilding geometry is harmless to independent
native images but must not silently carry dependent references across a change.
The current shared encoder protocol has no reset method: failed/discontinuous
encoding starts a fresh prepared operation under that protocol. Do not invent
an encoder reset call that only the decoder contract currently has. Any future
per-frame refresh request needs a reviewed shared/native control surface.

## Implementation sequence and gates

1. Strict conformance selection, one authoritative budget field, and generic
   job/input adapters; keep existing byte/pixel expectations on the native path.
2. Exact frame-byte and independent unconstrained policies, with explicit
   fidelity/limit resolution. Maximum-size rate allocation remains a separate
   addition with its own tests, not a renamed fixed-size mode.
3. Shared media ownership, metadata/limits/Pulse admission and cancellation;
   preserve native packet/strip streaming and measure adapter buffering/copies.
4. Monochrome/full-depth and sensor/precision tools, then weighting and buffer
   policy controls where needed. Each requires independent pixels and profiles.
5. Temporal coding, frame-buffer policy, refresh and discontinuity qualification.

Use shared conformance testkits for adapters and independent C bytes/pixels for
native paths. Include unsupported combinations, admission before allocation,
worker teardown, changed input content, zero-copy/strided views, aborted packet
operations, live open pipes, and frame timing/configuration epochs. Retain the
current allocation and malformed-input gates. Do not treat the presence of a
setter, enum variant or test file as implementation coverage.

Implementation follow-up is tracked in [future goals](https://github.com/imazen/zenjpegxs/issues/5).
