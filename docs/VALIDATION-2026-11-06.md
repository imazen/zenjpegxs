# Historical pristine-oracle validation — 2026-11-06

Reference: SVT-JPEG-XS `01bc7cc7123d2e4a3e330632fabec873f3cee62b` (686/686 source blobs verified).
The product forbids unsafe code; native C is confined to the unpublished test oracle.
These are enumerated synthetic configurations, not exhaustive coverage of JPEG XS inputs.

## Original oracle limit (resolved by the explicit patch)

This record describes the original run before 71d0b4dd. Four whole-frame Cpih+Sd fixtures read
uninitialized C tail rows; repeated scalar decodes differed and the all-cases gate deliberately
failed. The [patched-oracle validation](VALIDATION-SD-TAIL-2026-11-06.md) supersedes that limitation:
all four now run as ordinary strict cases in the 128/128 expanded gate. The measurements below
and their archived logs remain unchanged as provenance.

## Measured gates

| Gate | Identity passed / valid | Agreeing rejections | Selected | Execution |
|---|---:|---:|---:|---|
| Smoke | 38/38 | 0 | 38 | x86 |
| Format/depth/rate matrix | 1488/1488 | 192 | 1680 | x86, native ARM, AVX-512 SDE |
| Entropy/rate-control knobs | 1404/1404 | 36 | 1440 | x86, AVX-512 SDE |
| Geometry/slices | 728/728 | 352 | 1080 | x86 |
| Lossless | 816/816 | 192 | 1008 | x86 |
| CPU profiles/frame reuse | 1728/1728 | 576 | 2304 | x86, native ARM |
| Determinate decoder-only streams | 52/52 | 2 | 54 | x86, native ARM |
| WASI exported C fixtures | 38/38 | 0 | 38 | Wasmtime, scalar and SIMD128 builds |

Counts overlap across suites and must not be added as unique inputs. Identity includes C scalar
versus available C CPU tiers/threads, Rust encoder threads 1/4, decoder pixels and strided padding.
The expanded gates also exercise Rust decoder threads 1/4 and encoder reuse across changed/repeated frames.

Kernel gates execute 8 effective token permutations on the AVX2 host, 9 on native ARM, and 16 under
Sapphire Rapids emulation, including AVX-512/v4x and scalar fallbacks. They call real scalar C exports.
Native AVX-512 hardware execution and Windows/macOS execution were not measured.

The final bounded corruption campaign agrees with C acceptance without Rust panics for 4096/4096
payload mutations, 880/880 header mutations and 4097/4097 truncation positions. This is finite fuzz
coverage. Workspace tests pass, clippy is clean, and the no_std wasm32-unknown-unknown build passes.

## Reproduction and artifacts

Recipes are in [justfile](../justfile): `test`, `identity`, `special`, `corruption`, `check-target`,
`wasm-fixtures`, `wasm-gate`, `wasm-simd`, `sde`, and `sde-identity`. At this historical revision, mode `determinate` selected the stable subset and mode `all`
retained failing comparisons for the undefined C cases. Current recipes run all special fixtures.

Full local logs are preserved on i270 at `/mnt/v/output/zenjpegxs/validation-2026-11-06/`.
Manifest SHA256: `0b070b63e42a8bac556e93531e50f27f42719addd82748fee401f185feb8b28b`.
The manifest identifies every archived log by SHA256 and records the archive-time Rust source hashes.
It labels incomplete experiments; they are excluded from passing counts. Logs retain original commands;
not every earlier log was generated at the archive-time main commit (`ccafdac6`).
Native ARM logs are preserved beside them at `/mnt/v/output/zenjpegxs/native-arm/` on i270.
ARM matrix/kernel runs used `1bb889fd`; profile/frame-reuse runs used `31d30bea`; later ARM tests used
product source `5951ea68` plus the reviewed special fixture source subsequently landed on main.

Both delegated SWE-2 changes were independently reviewed. The special gate was strengthened to keep
undefined oracle cases failing explicitly. Both jj lane workspaces were forgotten and removed after
landing; their herdr tabs remain. The ARM Cargo output created for validation was removed after
preserving logs and source identity. No release or GitHub Actions run was initiated.
