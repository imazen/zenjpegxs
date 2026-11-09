# Checked padded data writer on i270

The encoder now selects branchless 64-bit stores for coefficient data when the
known data-packet length plus eight spare bytes fits the owned output window.
The original guarded writer handles tight windows and unary GCLI. Each group is
still split into at most 32-bit inputs. This follows the data-store portion of
[SVT's branchless writer change](https://github.com/OpenVisualCloud/SVT-JPEG-XS/commit/e3bf5a219d9adb1249be0c7f039e2f8f60bd2144),
without changing the C primitive's untouched-byte contract. Private const-generic
specialization keeps the guarded and padded inner loops separate.

Two reversed-order 300-frame photo counter pairs on the Core Ultra 7 270K Plus
use **4.375% / 4.361% fewer encoding cycles**, with 0.224% more instructions.
Scope: uniform quantization, 4 bpp, 1024×768, one worker on P-core 0, shared host.
Both binaries use local builds with the same compiler/lockfile, runtime dispatch,
and no target-cpu=native. The final binary is byte-identical to the measured
initial data-only candidate (SHA-256
`a899f069c993124475d6faeaeda18319dcef7ad5a52c474052bd3668d35cb273`).
These counters do not establish representative throughput or a current-C-main
comparison.

Expanding to padded unary GCLI and 56-bit data puts saved 4.473% / 4.726% cycles
but added 5.559% instructions. Keeping only the wider data puts saved 2.648% /
4.718% cycles and added 0.180% instructions. The simpler 32-bit-chunk data-only
version is selected; no clear extra benefit justified either expansion.

Direct units compare guarded/padded bits and cursors across initial offsets,
random run lengths, coefficient lengths 0–97, every GTLI and sign mode, and
eight dispatch permutations. They check window admission and that stores remain
within the reserved eight-byte spare region. Workspace clippy and 40 product
units pass. Tight-window upstream primitive tests retain full untouched-byte
assertions. The initial selected data-only frame gates pass 38 smoke, 1404 option,
816 lossless and 1488 matrix cells, with the original agreeing-rejection controls;
aarch64/i686/wasm32 no_std and optional AVX-512 checks pass.

Receipts: [selected data-only counters](branchless_data_counters_i270_2026-11-09.json),
[unselected unary/wide variant](branchless_wide_unary_counters_i270_2026-11-09.json),
[unselected wide-data variant](branchless_wide_data_counters_i270_2026-11-09.json).
They preserve raw counters, binary/stream hashes, commands and artifact paths.
Baseline is `55c6e72c728a`. The [final frame receipt](branchless_frames_i270_2026-11-09.json) records all 16 launches passing exact C encoder-byte/decoder-pixel controls at one/four workers on photo/screen inputs. Two of the 16 frame-stage pairs qualify under the unchanged quiet-load gate: photo/four-worker encode averages 2.634→2.641 ms and decode 1.919→1.987 ms. The reversed-order repeat does not qualify. These results do not establish a wall-clock improvement. The final upstream selection executes 32/32 Rust-bound cases with zero failures or skips and per-case Rust-call evidence.

```text
Selected data-only counters: rc=0 6s | peak-RSS 0.03GiB | min-avail 24933MiB | peak-load 2.63
Initial data-only frame/portable gates: rc=0 17s | peak-RSS 0.29GiB | min-avail 24552MiB | peak-load 2.75
Final paired frames: rc=0 43s | peak-RSS 0.14GiB | min-avail 24864MiB | peak-load 3.61
Final original C++ fixtures: rc=0 30s | peak-RSS 0.40GiB | min-avail 24162MiB | peak-load 3.91
Final rebuild/clippy/units: rc=0 22s | peak-RSS 0.44GiB | min-avail 24410MiB | peak-load 3.33
```
