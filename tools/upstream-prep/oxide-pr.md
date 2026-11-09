# Apply the reference joint 2D DWT pass order

Joint forward 5/3 levels currently split horizontally before vertically; the
inverse does the reverse. Integer rounding makes those compositions different.
For input rows `[0,0]` and `[1,0]`, vertical-then-horizontal gives LL/HL/LH/HH
`[1,-1,1,-1]`, while the current implementation gives `[1,0,1,-1]`. A matching
self-roundtrip cannot decide which order interoperates.

This change runs joint forward levels vertical-then-horizontal and inverse
levels horizontal-then-vertical, reusing the existing 1D kernels. Cascades use
the corrected primitives. It uses direct row slices and column scratch retained
outside the loop; it adds no transpose wrapper or API changes.

Independent reference:

- [Official ISO/IEC 21122-5 edition-3 software](https://standards.iso.org/iso-iec/21122/-5/ed-3/en/ISO_IEC_21122-5_ED-3.zip),
  archive SHA256 `36efc26b92a09b7447bc6e580c902d5c19ee9e919b324609768e390d38621835`.
- Archive-relative `libjxs/src/dwt.c:160–175`, `dwt_forward_transform`:
  vertical then horizontal within every joint level.
- `libjxs/src/dwt.c:142–158`, `dwt_inverse_transform`: horizontal then vertical,
  after the horizontal-only levels. Source-file SHA256
  `8054b61afb139a4a889aed8b6830bcaf03e81e4115c0bfa00ae34bc636f7ccaf`.

No reference implementation source was copied into the patch. The included
standalone driver links against the public archive to regenerate the compact
coefficient fixture. These are executable reference-software citations; no
unseen normative Annex E wording is asserted.

The literal witness and independent coefficient regression both fail against
base `19cbdbb92f4d244fc5a0ddc40db67bbb793e436d`. The patch also retains original
lossless identity checks and numeric approximation bounds. Fifteen encoded
SHA256 pins change because they contain joint levels; the horizontal-only
Light-Subline pin stays identical. The companion ledger records every old/new
hash and rationale.

Validation receipts and the complete command list accompany the prepared patch.
Br signalling and first-precinct prediction flags under raw fallback are separate
questions and are deliberately outside this correction.
