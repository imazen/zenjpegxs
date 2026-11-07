# Decoder assembly comparison — 2026-11-07

The remaining decoder gap has concrete instruction/control-flow differences.
Both implementations use AVX2/BMI2 on the measured Ryzen 9 5900XT. Rust already
matches C's zero additional steady-state allocation calls. The findings below
come from the actual timing executable, not a separately compiled kernel.
They identify optimization candidates, without claiming a measured speedup
from changes that have not been made.

## Scope and counters

Photo 1003, 1024×768 RGB8, 4 bpp, LowLatency + RCT, one physical core.
The 300-frame isolated counters and 1,000-frame sampled profiles both check C
pixel parity. Native executable SHA-256:
`f71e36fb3cfbea90bb9d93cee71bb1cbf071ef0cdc0309de78d484bc2d7d02db`.
Build snapshot `8c484bfc9d30188269d82684e57f65a6dad2c21c`, landed codec
`89a2227d37a34a674b33c01766e49efa211fa8d6`.

| 300-frame counter | Rust | C |
|---|---:|---:|
| Retired instructions | 31,149,672,335 | 14,755,010,830 |
| Retired branches | 4,629,982,748 | 1,126,008,991 |
| Branch misses | 42,538,597 | 18,819,818 |
| User cycles | 9,769,982,999 | 4,722,116,251 |

Rust retires 2.111 times the instructions and 4.112 times the branches for this
workload. These ratios are not representative wall-clock speed ratios. The
separate [468-cell comparison](performance_2026-11-07.md) reports that scope.
The matched cache recording already shows fewer Rust L2 data misses than C
(20,353,042 versus 25,700,550). Allocation and cache-miss counts alone therefore
do not explain the remaining CPU difference.

Sampled self-cycle shares, each relative to its implementation's own recording:

| Rust function | Share | Related C function | Share |
|---|---:|---|---:|
| `__attune_unpack_data_v3` | 28.52% | `unpack_n_groups_bmi2_impl` | 16.68% |
| `scale_out_8_v3` | 11.27% | `linear_output_scaling_8bit_line_avx2` | 4.85% |
| `__attune_k_idwt_h_v3` | 12.84% | `idwt_horizontal_line_lf16_hf16_avx2` | 9.04% |
| libc `__memmove_avx_unaligned_erms` | 13.15% | same libc symbol | 3.57% |

C also spends 6.65% in its separate 32-bit-low-band horizontal IDWT. Rust's
23.75% `unpack_jobs` share contains inlined entropy work; the function name is
not evidence that thread scheduling consumes that share. These are different
function boundaries and denominators, so subtracting percentages does not
predict an optimization's total effect. The libc profile does not establish
how much copying belongs to each caller.

## Unpacking: work per group and a tiny copy call

Rust `unpack.rs::unpack_data` iterates `dst.chunks_mut(4)`, tests each GCLI and
builds a temporary four-coefficient array. In the emitted loop, both empty and
nonempty groups reach an out-of-line `memcpy` call at `0x1f3cbe`; the copy size
is at most eight bytes. The variable final-chunk length survives into this loop.
Full groups therefore also pay this generic copy/loop machinery.

Rust's active-group transpose uses four `pext` instructions, then `vpinsrw`
to assemble lanes, a packed shift, sign-byte inserts and a stack temporary.
C also uses four `pext` instructions, but assembles one 64-bit value with
shifts/ORs and writes it directly. BMI2 availability is not the missing piece.

C first clears the destination, then examines up to 32 GCLI values together:

```asm
vmovdqu   (...), %ymm2
vpminub   %ymm1, %ymm2, %ymm0
vpcmpeqb  %ymm2, %ymm0, %ymm0
vpmovmskb %ymm0, %r8d
not       %r8d
tzcnt     %r8, %rdx
```

That mask visits active groups with `todo &= todo - 1`, skipping individual
empty-group branches and copies. The successful fast path stores a complete
decoded group with `mov %rcx,(%rax,%rsi,8)` at `0x24b0a9`.
Short/corrupt input still has a separate C tail. Rust also retains byte-window,
packet-budget and tail checks in its generic group loop.

The first candidate is a full-group loop with a separately checked tail,
followed by the same active-group mask strategy. Safe fixed-size chunks can
express direct full-group stores; this does not require unsafe Rust or removing
corrupt-input checks. The effect still needs parity gates and repeated timing.

## Output conversion: 64-bit lanes versus 32-bit lanes

Rust `kernels.rs::scale_out_8` computes a wrapping 32-bit offset addition,
widens to `i64`, adds rounding, shifts, narrows and clamps. LLVM preserves that
contract. Its eight-pixel vector iteration includes:

```asm
vpmovsxdq ...                  # split into 64-bit lanes
vpaddq    ...
vpsrlvq   ...                  # signed shift emulation continues below
vpxor     ...
vpsubq    ...
vpshufb   ...                  # narrow/assemble byte output
vpblendvb ...
vmovq     ...                  # eight output bytes
```

C's explicit sixteen-pixel AVX2 body stays in 32-bit lanes:

```asm
vpaddd    ...                  # two vectors
vpsrad    ...                  # arithmetic shift directly in 32-bit lanes
vpminsd   ...
vpmaxsd   ...
vpackusdw ...
vpermq    $0xd8, ...
vpackuswb ...
vpermq    $0xd8, ...
vmovdqu   %xmm0, (...)         # sixteen output bytes
```

This is a useful case where target-feature dispatch alone does not produce
the desired arithmetic width. A narrower implementation must prove the valid
input range or retain an exact wide fallback. Existing extreme-value, rounding,
scalar/tier and pixel-identity expectations must remain unchanged.

## Horizontal inverse wavelet

Both paths now use packed sign-extension loads (`vpmovsxwd`). Remaining Rust
differences include a low-band `S16`/`S32` selection inside each vector iteration,
block-range checks, `vpermd`/`vpblendd` neighbor construction, and extracting
the final even value to a general register before reinserting it next iteration.
C has separate functions for the two low-band types, carries the even vector
in a vector register and uses `vperm2i128`/`vpalignr` for its neighbor alignment.
Rust also uses lane-variable `vpsllvd` for a uniform shift where C emits
`vpslld`. These are concrete differences, not proof that each is costly.

Specializing the low-band representation and proving whole-row extents before
the loop are candidates after the unpack/scaling work. The prior per-lane
bounds-check issue has already been improved; this report describes the current
binary, not the earlier unfixed kernel.

## Raw evidence and reproduction

Original CPU/stat/IBS recordings remain in the [sealed archive](optimization_2026-11-07.pointer.md),
under `direct-final-profile-v2/`. Seven new annotations live at:

- tower: `/mnt/user/coefficient/output/zenjpegxs/decode-assembly-2026-11-07/`
- verified r5900xt view: `/mnt/tower/output/zenjpegxs/decode-assembly-2026-11-07/`

All seven backup file hashes pass. Annotation `SHA256SUMS` SHA-256:
`ec2ec13baa82c73cbb98b0981ac7854e96c4a8869edee6ac59f88e32483e958c`.
`provenance.json` records the executable, source, workload and original recording
directory. The original sealed archive was not modified.

Use `just profile-annotate <recording-directory> <symbol> <fresh-output>`.
Each annotation preserves the complete command, stdout/stderr and resource
trailer. The largest measured annotation RSS is 0.12 GiB. For example:

```text
run-heavy: done rc=0 1s | peak-RSS 0.12GiB | min-avail 48676MiB | peak-load 0.42
```
