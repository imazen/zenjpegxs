# Current C / Rust comparison — 2026-11-07

Status: measurement in progress. The full frozen 468-cell RGB8 grid is running
on r5900xt, preceded and followed by the four-cell photo control. No full-set
result is available yet. Source and sampling settings are unchanged from the
[inner-loop refresh](inner_loops_2026-11-07.md) and [protocol](README.md).

The small-image buckets are complete at the 202-cell preview. Mean-based
geometric-mean Rust/C decode time ratios are 0.758/1.197 for the 64-pixel bucket
(one/four cores, 24 cells each) and 0.976/1.023 at 256 pixels (72 cells each).
The other 276 planned cells must finish before reporting the full-set ratio.
Preview artifacts are in `preview-through-small/`; they are not the final analysis.

At the 340-cell preview the 1024-pixel bucket is also complete (72 cases per
core budget): mean-based Rust/C decode ratios are 1.000 on one core and 1.096
on four cores. Median-based ratios are 0.946 and 1.201 respectively. Native-size
measurements are still incomplete. Preserve `preview-through-1024/` separately.

Codec source: `bebb7e3cb6e1d498dbf84883533ca72a437d81eb`.
Executable SHA-256:
`1efeeb2f8125bc7901dd18951640e67b9472bc072c521c7f3722e28513ec1552`.
Both implementations share this executable. Rust/C encoding and decoding use
reusable output (protocol 7); C owned-output encoding remains a control.

Live evidence: `r5900xt:~/tmp/zenjpegxs-vs-c-20261107/`.
The existing driver records the exact frozen plan, current cell, verified driver
PID, per-cell commands, zenbench results, byte streams and checksums. Read its
`full/progress.json` and confirm the PID with `tools/performance-status.py`;
a stale progress file alone is not evidence of a running job. The initial
full-run driver PID is 616051. The supervising session holds the source-only
staging lock at `~/tmp/zenjpegxs-inner-loops-20261107/.workongoing`.

The initial four-cell control passes all byte/pixel checks and 30 rounds per arm,
with no global unreliable/incomplete flags. This is one launch, not the full grid.

| Preset | Cores | C decode ms | Rust decode ms | Rust / C time |
|---|---:|---:|---:|---:|
| RCT | 1 | 6.613 | 6.879 | 1.040 |
| RCT | 4 | 1.762 | 1.940 | 1.101 |
| Independent RGB | 1 | 6.484 | 6.751 | 1.041 |
| Independent RGB | 4 | 1.971 | 2.116 | 1.074 |

Times are arm means in this photo 1003 / 1024×768 / 4 bpp control. Values above
one mean Rust takes longer. CPU frequency is uncontrolled; same-binary controls
will measure movement across the full run.

```text
run-heavy: done rc=0 20s | peak-RSS 0.17GiB | min-avail 48454MiB | peak-load 0.33
```
