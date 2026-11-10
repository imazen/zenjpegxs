# Inline data writer on i270

Two reversed-order, 300-frame photo encoding counter pairs on the Core Ultra 7
270K Plus use 7.816% / 8.016% fewer user cycles and 6.263% fewer instructions.
This measures uniform quantization at 4 bpp, 1024×768, one worker on P-core 0;
it is not a representative-corpus throughput claim or a current-SVT-main comparison.
Both binaries were rebuilt locally with the same compiler/lockfile and runtime
dispatch, without target-cpu=native. Existing training jobs continued.

The change follows [SVT's local-writer optimization](https://github.com/OpenVisualCloud/SVT-JPEG-XS/commit/655f6785ab4d24a4f5e91bc0ad4f4e8c16406375).
Copying accumulator/cursor alone left an outlined closure call per four-coefficient
group and did not improve counters. The final implementation also makes group
serialization always inline inside the selected ISA leaf. Objdump of the measured
AVX2 leaf confirms that the group-loop closure call is gone. Guarded 32-bit flushes,
short output windows, partial groups and cursor behavior remain unchanged.

All 32 selected original upstream Rust-bound packing/bitstream cases pass, with
zero failures or skips and per-case Rust-call checks. Workspace clippy and all 36
product unit tests pass. All 16 paired photo/screen frame launches at one/four
workers pass existing C encoder-byte and decoder-pixel controls in deadzone mode.
However, **0/16 frame-stage pairs qualify under the unchanged quiet-load gate**;
no wall-clock speedup is reported from that shared-load run.

[Counter receipt](inline_writer_counters_i270_2026-11-09.json) and
[frame receipt](inline_writer_frames_i270_2026-11-09.json) preserve identities,
commands, raw values and artifact paths. Baseline is `266222e3164a`; candidate
source hashes and binary hashes are in the receipts. Full upstream logs/XML are
in `inline-writer-upstream-01` beside those artifacts. Scope is the selected tests,
not the full upstream unit inventory.

```text
Build/clippy/units: rc=0 27s | peak-RSS 0.43GiB
Counter pairs: rc=0 7s | peak-RSS 0.03GiB | min-avail 22369MiB | peak-load 5.88
Paired frames: rc=0 44s | peak-RSS 0.14GiB | min-avail 22561MiB | peak-load 5.12
Original C++ fixtures: rc=0 32s | peak-RSS 0.39GiB | min-avail 21819MiB | peak-load 6.00
```
