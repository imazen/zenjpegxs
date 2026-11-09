# Unary-run candidate: retained as a test witness

The byte-table batch decoder is **not enabled in production**. On the requested
Core Ultra 7 270K Plus, it did not demonstrate an improvement over the existing
word/leading-zero reader. Two reversed-order 300-frame photo counter pairs show
4.25% more instructions and 2.19% / 0.52% more cycles. Concurrent training was
active; all 16 frame-stage pairs fail the unchanged global quiet-load gate, so
there is no clean wall-clock speed claim.

Both candidates were rebuilt on i270 with the same compiler and lockfile,
runtime dispatch and no `target-cpu=native`. Workloads use P-core 0 for one-core
cases and P-cores 0–3 for four-core cases, with an 8 GiB cap and no swap. Existing
training jobs continue. All 16 timed binary launches retain exact C encoder-byte
and decoder-pixel checks. The [counter receipt](unary_candidate_i270_2026-11-09.json)
records the raw numbers, identities and resource logs. Frame results and load
flags remain at the receipt's artifact root, alongside the frozen source export.

The candidate follows [SVT's AVX2 byte-table approach](https://github.com/OpenVisualCloud/SVT-JPEG-XS/commit/00732d8f4e06fb322123b6fa4a21343d05e24536):
collect terminating-bit positions, compute lengths in SIMD lanes and scatter
significant groups backward. Every load is bounded by physical input and bit
budget; incomplete or overlong runs retry the unchanged scalar reader, including
its error-row writes and cursor behavior. The native AVX-512 VBMI2 decoder is
not implemented here.

The activated experiment is commit `56ae9882f748bad9a47630fdf559bea84deeabde`.
The final version keeps the candidate and its test corpus under `cfg(test)`.
The production `read_gcli` function is text-identical to commit `266222e3164a`.
Tests cover known codes 0–31, every start bit, exact/truncated budgets, terminated
overlong codes, prediction/significance modes, absent predecessors, short physical
windows and retained error/cursor state across seven available dispatch permutations.
Workspace clippy, all 36 product units and the no_std library check pass.
These findings apply to this candidate and measured inputs, not every possible
unary decoder or a current-upstream C performance comparison.

```text
Local candidate build/tests: rc=0 40s | peak-RSS 0.50GiB | min-avail 21396MiB | peak-load 8.42
Local baseline rebuild: rc=0 6s | peak-RSS 0.43GiB | min-avail 21705MiB | peak-load 6.27
Shared-load paired frames: rc=0 47s | peak-RSS 0.14GiB | min-avail 22245MiB | peak-load 6.74
Counter pairs: rc=0 6s | peak-RSS 0.03GiB | min-avail 22362MiB | peak-load 5.49
Retained-scalar gates: rc=0 18s | peak-RSS 0.41GiB | min-avail 21691MiB | peak-load 6.51
```
