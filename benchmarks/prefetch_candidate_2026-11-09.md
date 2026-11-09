# Page-ahead input prefetch: not enabled

The measured candidate follows [SVT's 4 KiB input prefetch change](https://github.com/OpenVisualCloud/SVT-JPEG-XS/commit/9375a40a):
scale 64 byte samples or 32 word samples per block and prefetch 4 KiB ahead.
Borrowed source slices extend through the remaining plane while destinations
remain one row, so safe bounds checks can admit hints across row boundaries.
Hints stop at the physical borrow end; output does not read stride padding.

On the Core Ultra 7 270K Plus, two reversed-order 300-frame encoding pairs show:

| Input, one worker, uniform 4 bpp | Extra cycles | Extra instructions |
|---|---:|---:|
| Photo 1024×768 | 0.740% / 0.935% | 1.207% |
| Screen 1920×1080 | 0.472% / 0.399% | 1.321% |

These reused-input counter workloads do not measure cold DRAM streaming. The
candidate did not improve either measured input, so production keeps the
original scaling loops and original row borrows. No wall-clock or universal
prefetch conclusion is claimed. [Photo](prefetch_photo_i270_2026-11-09.json) and
[screen](prefetch_screen_i270_2026-11-09.json) receipts preserve raw counters,
commands, binary/input identities and artifact paths. Both binaries use local
builds, identical compiler/lockfile, runtime dispatch, no native CPU flag.

The activated experiment is `a0d2350a8b9dc634b6c1d21a74d3914c7473f8f7`;
reproduce it with Rust 1.99. The original 44-unit experiment source snapshot is
preserved in `prefetch-activated-source` beside the receipts' artifact directories.
The final production kernels file prefix and entire DWT module are text-identical
to the aligned baseline `436897ce10cc0b1323a3f8f1fd5f0a42af9ed029`.

Current [Rust 1.99 documents _mm_prefetch as safe](https://doc.rust-lang.org/core/arch/x86_64/fn._mm_prefetch.html),
but the Rust 1.89 MSRV compiler reports E0133 for the direct intrinsic. The final
code therefore retains the row-boundary assertions against the original safe
scaling functions, rather than retaining the intrinsic in product unit code.
No unsafe exception, compiler-version gate or skipped assertion is added.

Workspace clippy and all 44 final product units pass. The new scaling controls
cover short input, extended plane borrows, physical offsets, row lengths through
8193 samples, 8/16-bit input, masked and MSB scaling, and eight dispatch
permutations. The same new test passes on Rust 1.89. The full upstream audit in
the alignment report covers the unchanged production loops; it was not rerun
just for the test-only boundary assertions.

```text
Activated build/clippy/44 units: rc=0 28s | peak-RSS 0.50GiB | min-avail 25414MiB | peak-load 2.69
Photo counters: rc=0 6s | peak-RSS 0.03GiB | min-avail 26025MiB | peak-load 2.65
Final restored build/clippy/44 units: rc=0 21s | peak-RSS 0.45GiB | min-avail 25382MiB | peak-load 1.66
Restored scaling test on Rust 1.89: rc=0 4s | peak-RSS 0.46GiB | min-avail 25725MiB | peak-load 1.56
```
