# Upstream JPEG XS patch preparation

Prepared and independently reviewed 2026-11-09; external submissions remain
unposted. Project preparation is integrated into the streaming API review branch. The numerical implementation and existing
identity expectations in this repository are unchanged.

## Current sources and independent anchor

- [SVT current main](https://github.com/OpenVisualCloud/SVT-JPEG-XS/commit/4d7e116c3ef259529a0917060e5b113834ed4894).
- [OxideAV current master](https://github.com/OxideAV/oxideav-jpegxs/commit/19cbdbb92f4d244fc5a0ddc40db67bbb793e436d),
  still package version 0.0.9; this differs from published source revision
  `c1dedcdf18cda1840da42f1c8e5ac42f709959d5`.
- [Official ISO/IEC 21122-5 edition-3 software archive](https://standards.iso.org/iso-iec/21122/-5/ed-3/en/ISO_IEC_21122-5_ED-3.zip),
  independently downloaded SHA256
  `36efc26b92a09b7447bc6e580c902d5c19ee9e919b324609768e390d38621835`.
  `libjxs/src/dwt.c:143–175`: inverse horizontal then vertical at joint
  levels, forward vertical then horizontal; horizontal-only levels surround
  the joint cascade in reverse order. File SHA256
  `8054b61afb139a4a889aed8b6830bcaf03e81e4115c0bfa00ae34bc636f7ccaf`.
- The same archive's `libjxs/public/libjxs.h:89–101` defines Unrestricted
  as zero and MLS.16 separately. `libjxs/src/xs_config.c:100–153` contains
  Main/High/MLS parameter rows; `xs_config_validate:3222–3233` checks
  vertical limits and `:3278–3283` requires Br in {4,5}.
  Configuration file SHA256
  `73a7c0b484fd47f5247f0922c0df3c36f631f1d96f5d1f43ca3b45528fd99a79`.

The [Part 1 edition-3 catalogue](https://www.iso.org/standard/85247.html)
and [Part 2 edition-3 catalogue](https://www.iso.org/standard/85250.html)
identify the applicable standards. Full normative Annex E and header syntax
were not independently available in the downloaded preview. Transform order
and Br conclusions here are executable-reference-software findings; no unseen
normative wording or table numbers are asserted. Part 2:2024 A.2.1/Table A.1
lists Main precision choices as discrete sets and limits vertical levels;
its [ISO preview text](https://standards.iteh.ai/catalog/standards/iso/9b3ad91a-5b37-4ed7-879a-01418e4c5a4c/iso-iec-21122-2-2024)
also shows Rl=0 and 16-image-row slices for Main. The PDF preview alone ends
before these tables. High/MLS restrictions are also visible in Part 2:2022 Tables A.3/A.4
([ISO preview text](https://standards.iteh.ai/catalog/standards/iso/60dea5a5-f603-4f3c-a248-c1f7ecdf151d/iso-iec-21122-2-2022)).
The edition-3 software MLS default Rl=1 is not used as a normative restriction.
No reference implementation source was copied into either production patch.

## OxideAV DWT correction

The existing row/column kernels are reused directly. Joint forward passes now
run vertical then horizontal and inverse passes reverse them. Cascades call
these same corrected primitives. No transpose wrapper is used. Row slices go
directly to the horizontal kernels; column scratch is allocated once outside
the column loop. Existing 1D-kernel scratch allocation remains.

The integer witness is input rows `[0,0]`, `[1,0]`: independent two-sample
lifting gives LL/HL/LH/HH `[1,-1,1,-1]`; current upstream emits `[1,0,1,-1]`.
All four exact final regression tests fail against pristine upstream and pass
after correction, including separate literal forward/inverse witnesses. The final fixture covers 798 geometry/depth/fractional/cascade
cells, including every numerical level pair through eight, both parities and
fractional shifts 0/6/8. The reference level-8 driver composes one plus seven
levels because its level fields are signed four-bit values. All source values and expected-coefficient fingerprints are replayable
with [the companion C driver](../tools/upstream-prep/reference-dwt.c), linked
to the unchanged public ISO source. It verifies the reference inverse too.

A second regression enumerates 64,827 signed-edge 2×2 inputs across precisions
8–16 and fractional shifts 0/6/8, comparing both directions to independently
derived pair equations. The original complete run passes 65/65 ISO vectors with zero unsupported or
failed streams, 695 unit tests, five conformance-harness tests, two encoder
hash tests, 11 registry/container tests and one doctest. The final separate
inverse witness increases the unit total to 696, all passing; final clippy
with warnings denied also passes. The production transform body is identical
across these runs; only test coverage and comments were subsequently extended.

The DWT correction changes 15/16 frozen encoder hashes. The horizontal-only
Light-Subline control stays identical. Every old/new SHA256 and per-case rationale
is in [the approved golden ledger](../tools/upstream-prep/oxide-dwt-golden-review.json).
The user approved these corrections on 2026-11-09; no numeric assertions,
source-identity checks or approximation bounds were removed or relaxed.

## SVT automatic profile correction

Auto-selection uses the finalized configuration. Non-discrete precisions
9/11/13/14 use Unrestricted, preserving encoding support and ABI. With valid
precision, raw-disabled 16-row lossy configurations select Main at V0/V1 and
High at V2. Rl=1 defaults use Unrestricted rather than falsely claiming Main
or High. MLS.12 is limited to 8/10/12, Rl=0 and 16-row slices; long-header enforcement also
falls back to Unrestricted. Explicit nonzero profile overrides remain verbatim;
zero still means automatic at the API boundary. No new sentinel or public API
is introduced. This fixes static declarations, not a complete temporal buffer
model qualification.

New tests check 476 accepted configurations and 112 explicit rejections,
covering every integer input precision 8–14 and the six sampled normalized encoder layouts. RGB/RGBA aliases are normalized
before selection; the matrix does not separately exercise those aliases.
The [actual-header audit](../tools/upstream-prep/svt-profile-audit.json) finds
392 changed and 84 unchanged declarations in those 476 stream pairs. Only Ppih
changes: 374 final declarations are Unrestricted; 18 are High.
476 pairs compare automatic versus legacy explicit declarations: every byte
outside the two Ppih bytes and every active decoded sample must be identical.
The user approved correcting the three original default-header expectations.
The exact final 42-test selection has seven failures on pristine upstream and
passes all 42 after correction, including positive Main/High encoded headers.
The [unmodified ISO decoder sample check](../tools/upstream-prep/svt-reference-samples.json)
also passes all 476/476 streams sample-for-sample. This is a focused profile gate,
not a rerun of every SVT unit or a new Windows/ARM qualification.

## Cases kept separate

- Br=8 is inconsistent with the edition-3 reference validator. Br=4 permits
  GCLI counts only through 15; Br=5 permits through 31. MLS.16 uses Br=5
  in the reference table. An isolated Br=4 copy fails six of ten existing 16-bit tests and both added
  domain/edge tests (count 16 exceeds cap 15). Br=5 passes all ten existing
  16-bit tests, every value 0–65535 in a 256×256 plane, and all binary 2×2
  edge patterns tiled with/without RCT. The unmodified ISO decoder also
  reproduces all 33 source-domain streams exactly; see the
  [independent Br=5 receipt](../tools/upstream-prep/br5-reference-domain.json). A production selection policy across
  every tool, profile, edition and precision remains unproved. These are
  diagnostic copies, not released-peer interoperability or a submitted fix.
- First-precinct prediction under raw fallback remains unresolved as a syntax
  question. `libjxs/src/packing.c:719–727` reads raw GCLI values and returns
  before consulting prediction; `:1030–1033` reads D flags without a first-row
  rejection. This proves software behavior, not normative permission. No
  proposed decoder relaxation or encoder prohibition is included.
- Part-2:2019 profile coverage versus newer codepoints is an edition/support
  boundary, not itself a decoder correctness defect.
- Existing SVT reconstruction fixes remain separate. Current main still
  contains the faulty final-Sd row remainder and short-first-slice capacity
  check. Existing fork commits are referenced rather than reimplemented:
  [final Sd precinct](https://github.com/lilith/SVT-JPEG-XS/commit/62ff8c395125f33afba36875b6ede16a77b7dde6)
  and [all undecomposed rows](https://github.com/lilith/SVT-JPEG-XS/commit/e877ad14277e).
  The third local oracle patch still needs its own independent upstream test
  preparation; it is not silently folded into the profile correction.

High 420.12 and the zero Unrestricted codepoint also have direct normative
anchors: ISO/IEC 21122-2:2022/Amd 1:2022, A.2.1 replacement Table A.3 and
A.2.2 replacement Table A.7 ([ISO amendment preview](https://cdn.standards.iteh.ai/samples/84584/0f72bf975aac40449c334ec3334ed42c/ISO-IEC-21122-2-2022-Amd-1-2022.pdf)).
These confirm the High 420.12 precision set, V1/V2, Rl=0, 16-row slices,
and Unrestricted Ppih=0 without inferring normative permission from defaults.

## Prepared fork patches and review gate

- [SVT prepared commit 2c479dd3](https://github.com/lilith/SVT-JPEG-XS/commit/2c479dd3314206410940f1cfaf64a97f50b4d72c),
  branch `fix-auto-profile-constraints`, based on current upstream main above;
  [replay-driver head e15eb08e](https://github.com/lilith/SVT-JPEG-XS/commit/e15eb08ea5cf59608f380ea2c67d4832052073f9)
  includes independent sample-check source and commands.
- [OxideAV production correction 6e8a13d7](https://github.com/lilith/oxideav-jpegxs/commit/6e8a13d7a5433c85111f0d682febad7275f758c6),
  branch `fix-joint-dwt-order`; [test-only head a7185d1e](https://github.com/lilith/oxideav-jpegxs/commit/a7185d1edd04b34e6e531bc37030ff209c7bc509)
  asserts the complete fixture counts.
- Complete unposted text: [SVT PR draft](../tools/upstream-prep/svt-pr.md) and
  [OxideAV PR draft](../tools/upstream-prep/oxide-pr.md).

Fork pushes are verified by fetched remote ancestry and source-blob hashes.
No upstream PR, issue or comment was posted. Coordinator review is complete;
project preparation is included in [draft API PR 2](https://github.com/imazen/zenjpegxs/pull/2),
not the project's default branch.

The [verification receipt](../tools/upstream-prep/verification.json) records
exact commands, before/after values, log SHA256s and preserved binary identities.
The full logs, streams and binaries remain outside git.

The 476-row per-stream ledger (202,724 bytes) stays outside git; its filename
and SHA256 are in the small profile audit. It identifies every changed header
and records full-stream, normalized-payload and decoded-sample hashes.

## Independent coordinator replay

The coordinator reviewed the production diffs and profile-table citations,
verified both fork heads, then rebuilt from archives of those exact heads. A
fresh download of the official edition-3 software reproduced all 798 coefficient
cases under UBSan and matched every active decoded sample in 476 freshly
generated SVT streams. The exact retained before-test binaries reproduced four
OxideAV failures and seven of 42 SVT failures; rebuilt final sources passed
696 OxideAV units, its two encoder-pin tests and all 42 selected SVT tests.

All 16 original log hashes and nine preserved binary hashes were checked. The
original 65/65 ISO conformance run was verified from its hashed log; it was not
rerun by the coordinator. The final OxideAV changes after that run only add
assertions inside tests. No full SVT unit or Windows/ARM qualification is claimed.

[Coordinator receipt](../tools/upstream-prep/coordinator-review.json) records
source identities, commands and log hashes; [replay runner](../tools/upstream-prep/coordinator-review.py)
is available through the companion justfile. The serialized replay completed
in 59 seconds: `run-heavy` recorded peak RSS 0.57 GiB, minimum available memory
46,917 MiB and peak load 1.91. These are verification-run resources, not codec
performance measurements. Br selection policy and normative raw-fallback D
validity remain outside the two proposed fixes.
