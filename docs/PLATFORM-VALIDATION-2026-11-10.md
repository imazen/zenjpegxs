# Native platform validation, 2026-11-10

The product and test adapter now use the published archmage, archmage-macros and
magetypes 0.9.31 releases. Product signatures and arithmetic are unchanged.
The dependencies retain Rust 1.89 as their declared minimum version. The
product library passes both std and no_std checks with Rust 1.89. The external
runtime gate also passes strict Clippy on Linux and macOS.

## Windows x86-64

Native Windows 11 Pro, Rust stable 1.90.0, x86_64-pc-windows-msvc:

- All 38 frozen C byte/pixel fixture sets pass with one Rust worker.
- The same 38 sets pass with four Rust workers.
- The product library checks with `--no-default-features` (`no_std + alloc`).

These are native Windows executables, launched through a WSL SSH session. The
fixtures check exact encoder bytes and decoder pixels, including proxy modes,
MSB alignment and strided padding. They do not run the complete C++ unit ledger,
the packet-specific Rust units or a Windows ARM64 executable. The C build helper
still invokes Unix `cc`/`ar` and links pthread/m; the full C-oracle workspace test
command is not yet a native MSVC test command.

[The Windows runner](../tools/test-windows-runtime.ps1) puts PowerShell and its
children in a native Job Object with a 4 GiB aggregate commit cap, Idle priority
and four-CPU affinity, with descendants terminated if the runner closes.
Observed peak job commit is **826392576 bytes** for the initial cold build/run
and **319315968 bytes** for the final validation, not RSS.
The outer Linux resource wrapper observes the launcher, so its 0.00 GiB RSS
must not be reported as native Windows codec/build memory.

From native PowerShell at the repository root:

```powershell
./tools/test-windows-runtime.ps1 -Fixtures <fixture-directory>
```

## macOS ARM64

Native macOS 27.2 on Apple M6, Rust 1.99.1, aarch64-apple-darwin:

- All 38 frozen C byte/pixel fixture sets pass with one and four Rust workers.
- The product library checks with `--no-default-features`.
- Workspace strict Clippy, all-target tests, doctests and the strided reuse
  example pass against the explicitly wrapping C oracle described below.
- Product units pass 44/44, the private test adapter repeats those 44 product
  units successfully, and all five additional integration/oracle tests pass.
- Native C/Rust smoke 38/38, format/depth matrix 1,488/1,488, coding knobs
  1,404/1,404 and lossless 816/816 pass. Agreeing configuration rejections are
  counted separately: 0/38, 192/1,680, 36/1,440 and 192/1,008 selected cases.

The complete original upstream C++ ledger is a separate x86/ARM Linux result;
these macOS commands do not reclassify it as a macOS run. Log hashes are recorded in the
[receipt](../benchmarks/native_platforms_2026-11-10.json).

The macOS resource launcher uses a monitored process-tree RSS guard of 6 GiB,
not a cgroup hard cap. The runtime-fixture/no_std run reports:

```text
Runtime: rc=0 3s | peak-RSS 0.19GiB | min-avail 9739MiB | peak-load 1.73
Workspace and four identity suites: rc=0 74s | peak-RSS 0.23GiB | min-avail 9661MiB | peak-load 2.62
```

For a fresh native Unix run, `just native-platform <fixture-directory> <new-log>`
runs strict Clippy, workspace tests/doctests, the example, smoke/matrix/knob/
lossless identity suites, the external fixtures at workers 1/4 and a no_std check.
Set `RUN_HEAVY` to the resource launcher's path when it is not on PATH.

## Scalar C signed-overflow control

The first macOS workspace run passes 43/44 product units and fails the original
`kernels::parity::all_dispatch_tiers_match_real_c_kernels` assertion at the
four-value `scale_out_16` i32-extreme input. Rust returns `[0,0,4095,0]`; Apple
Clang's optimized scalar C returns `[0,0,4095,4095]`.

`linear_output_scaling_16bit_line_c` adds a positive offset to signed i32 input;
`i32::MAX + 524288` overflows. Rust already uses explicit wrapping arithmetic.
Compiling the same C source with `-fwrapv` makes the original assertion pass.
The oracle and its C shims now use that flag, and the source-cache key includes
it. No assertion, input, Rust arithmetic or expected pixel is changed. The
pristine pinned C source stays unchanged. Earlier benchmark receipts retain
their original compiler flags and are not new timings of this build.

## Remaining qualification

Windows ARM64 execution, native MSVC C-oracle workspace tests, full original
upstream C++ execution on these platforms and platform-specific performance/
streaming deadlines remain unmeasured. The Windows runtime results and macOS
workspace results do not imply those qualifications.
