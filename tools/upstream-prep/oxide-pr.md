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

Validation on the current upstream base:

```sh
cargo clippy --all-targets -- -D warnings
OXIDEAV_JXS_CONFORMANCE_DIR=/path/to/complete/iso-vectors cargo test --all-targets -- --nocapture
cargo test --doc
cargo test --lib reference_order_tests
```

The complete original run passes all 65 ISO codestream/reference-image pairs
with zero unsupported/failing streams, 695 unit tests, the encoder pins, 11
registry/container tests and the doctest. Adding a separately failing-before
inverse witness brings the final unit total to 696, all passing. The independent
fixture has 798 cases (all numerical level pairs through eight, both parities,
depths 8–16 in the small geometry set, fractional shifts 0/6/8). The direct
signed-edge regression checks and asserts 64,827 executed 2×2 cases. Final
clippy denies warnings. Production transform code is unchanged between the
complete conformance run and the final test-coverage extensions.

Before correction the independent inverse witness reconstructs `[0,-1,2,0]`
from the reference coefficients, rather than `[0,0,1,0]`. After correction both
literal directions and all coefficient/source checks pass. The reference driver
is also checked under UBSan. The [hash review ledger](https://github.com/lilith/oxideav-jpegxs/blob/a7185d1edd04b34e6e531bc37030ff209c7bc509/tests/data/encoder-dwt-hashes.json)
retains all 16 old/new pins. Native Windows/ARM execution of this proposal has
not been measured.

The exact final four ordering regressions fail together on pristine upstream
and pass together on the corrected code. Prepared series: production correction
`6e8a13d7` plus complete-fixture-count assertion commit `a7185d1e`.
