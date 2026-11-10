# CLI validation, 2026-11-10

`jpegxs-enc` and `jpegxs-dec` are implemented using the existing safe Rust codec.
No public codec signatures changed. Alternate-codec/container transcoding is
deferred. The [usage document](../rust/crates/jpegxs-cli/README.md) explains the
argument surface and intentional compatibility differences.

The final [receipt](../benchmarks/cli_2026-11-10.json) records compiled-source and
binary identities, frozen inputs, raw-artifact pointers and log hashes.

| Qualification | Linux x86-64 | macOS ARM64 | Windows x86-64 |
|---|---:|---:|---:|
| Frozen C fixture sets | 38/38 | 38/38 | 38/38 |
| Single-frame Rust encodes matching frozen C bytes | 150/150 | 150/150 | 150/150 |
| Rust decoder pixel comparisons | 403/403 | 403/403 | 403/403 |
| Advertised CPU-ceiling spellings exercised | 25 | 25 | 25 |
| Parser cases per binary | 16/16 | 16/16 | 16/16 |
| Process integration cases | 9/9 | 9/9 | 9/9 |

The 403 decoder comparisons are 400 single-frame frame/packet/proxy/MSB cells,
two five-frame replay cells and one prefixed-header search cell. Three-frame
changed-content encoding also matches frozen C frames in order, including
replay. NEON is accepted on ARM64 and explicitly rejected on x86-64; all other
advertised names/numeric aliases are exercised. CLI `--lp 0` is checked through
its one-worker diagnostic. Encoder modes exercise workers one/four and both
scalar/automatic dispatch.

Linux's optimized binaries pass 1,040 real process invocations against the
pinned, corrected C applications and frozen C streams. All 38 C application
encodes match those frozen streams too. Native macOS and Windows replays each
execute 591 commands against the same frozen streams and C-decoded pixel
oracles; the C applications are not being emulated on those hosts.

Thirteen original profile/level/colour parser cases have Rust assertions, with
three additional parser tests. Those 16 source cases run in each binary's test
harness; they are not 32 different original upstream cases. The original 53
mandatory C-control ledger entries remain unchanged and separately accounted for.

## Replay regression

A real process test truncates the input after the first decoded frame while
requesting three paced frames. Before the guard, replay repeatedly retries an
empty origin and the test fails at its five-second deadline. After the guard,
the CLI returns an error and retains exactly the completed frame's pixels.
The unchanged regression passes on all three native platforms. No existing
assertion or golden was relaxed.

## Build and resource scope

Rust 1.89 checks, optional AVX-512 compilation, strict workspace Clippy,
workspace all-target tests and doctests pass. The normal CLI dependency graph
excludes the C oracle, test FFI and alternate codecs. Linux optimized builds
use the workspace's thin LTO and runtime dispatch, without target-cpu=native.
These are correctness checks, not throughput/latency benchmarks.

The resource receipts are retained in the JSON. macOS uses a monitored RSS
guard; Windows uses a native 4 GiB Job Object aggregate commit cap and four-CPU
Idle-priority process affinity. Native Windows peak commit is not RSS; its
outer Linux launcher's reported RSS is not a Windows memory measurement.

Reproduce with `just cli-check`, `just cli-workspace`, `just cli-release`,
`just cli-c-apps`, `just cli-parity` and `just cli-native` (arguments are listed
by `just --list`). Native PowerShell uses `tools/test-windows-runtime.ps1 -Cli`
with explicit fixture and fresh output directories. Missing fixtures fail;
choosing native replay without C executables is an explicit caller option.

The existing original-unit ledger, exact missing SDK sample-pack shell goldens,
Windows ARM64 execution and every possible current-main CLI/malformed-stream
behavior remain separate qualifications. SVT-derived numeric exit values and
log formatting are intentionally not reproduced; CLI exit status is documented
as 0 success, 2 usage/configuration and 1 I/O/codec failure.
