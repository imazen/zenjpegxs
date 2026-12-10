# JPEG XS command-line tools

`jpegxs-enc` and `jpegxs-dec` are safe Rust applications using the `jpeg-xs`
library. They accept SVT-style encoder/decoder arguments, with Rust identity
in help/version output. They do not call a C codec or an alternate image/video
codec. Image/container transcoding is deferred during the codec-contract migration.

From the repository root:

```sh
cargo build --release --manifest-path rust/Cargo.toml -p jpegxs-cli
rust/target/release/jpegxs-enc --help
rust/target/release/jpegxs-dec --help
```

On Windows the executable filenames end in `.exe`. Rust 1.89 or newer is required.
To include optional AVX-512 kernels, add `--features avx512` when building; runtime
checks still select a supported implementation.

## Raw files

```sh
jpegxs-enc -i input.yuv -b output.jxs -w 1920 -h 1080 \
  --colour-format yuv422 --input-depth 10 --bpp 4 --lp 4
jpegxs-dec -i output.jxs -o decoded.yuv --lp 4
```

Input is headerless raw pixels. Planar `yuv420`, `yuv422`, `yuv444`, `yuva444`
and `yuva422` use Y/Cb/Cr(/A) order. `rgb`/`rgba` use R/G/B(/A), whereas `rgbp`
is interleaved R/G/B. Files in FFmpeg gbrp/gbrap order need their planes reordered
before use. The CLI does not infer a colour model or convert colour spaces.
All samples above 8 bits occupy little-endian 16-bit words. LSB alignment is
default; use the explicit MSB option for nonstandard aligned input/output.

Omit `-b`/`-o` to run without writing output. Existing output files are truncated;
input/output aliases, including hard links, are rejected before truncation.
On a processing/I/O error the output may contain incomplete data; a nonzero exit
status means it is not a complete successful result.

`-n 0` processes every complete input frame once. A positive count processes
exactly that many frames, replaying the file when necessary. Encoder trailing
partial-frame bytes are reported and excluded from replay, matching the C file
loop's complete-frame behavior. Decoder truncation is an error. If the input becomes empty during replay,
the decoder fails instead of retrying indefinitely. File paths are
required; `-` is not a stdin/stdout transport option in this interface.

## Packets, workers and CPU ceilings

Use `--packetization-mode 1` for incremental encoding and decoding. Encoding
still borrows one complete input frame, then writes each header/slice as it is
produced. Decoding reads one header/slice at a time and writes completed row
strips to their planar file positions. It does not wait to buffer the entire
compressed file. Lossless packet encoding is rejected; unsupported packet
decoding modes fall back to checked whole-frame decoding, as the C app does.

CLI `--lp 0` selects one worker. Positive values are Rust worker budgets, capped
to available CPUs, with a diagnostic when capped. This preserves the CLI's
minimum-work default, rather than the library's zero-means-auto default. It does
not reproduce SVT's internal stage-thread counts.

`--fps N[/D]` declares the frame/field rate used by automatic stream-level
selection (for example `--fps 30000/1001`). It does not pace processing.
`--limit-fps` only paces file replay and does not change the codestream.

`--asm` sets a runtime ceiling before workers start. `c` and legacy x86 ceilings
select the scalar kernel family; `avx2` disables AVX-512 and GFNI-specific tiers.
`max` permits all compiled, supported tiers. `neon` requires ARM64. No unsupported
ISA is forced. A scalar family can still contain compiler-generated baseline
instructions; no claim of identical assembly is made.

## Diagnostics and compatibility

Errors identify the option, file or frame/byte offset, and suggest a relevant
correction. Encoder `-h` means height; use `--help` for help. Numeric boolean
options require `0` or `1`. Unknown and repeated arguments are errors. BPP is
parsed as a checked rational, accepting decimal point or comma without floating
point. Malformed numbers are rejected instead of reproducing C numeric-prefix
truncation; decimal fractions use base ten even with leading zeros.

Settings, progress and summary statistics go to stderr; help/version go to
stdout. `-v 0` is quiet except errors and explicitly requested band diagnostics.
`--no-progress 1` suppresses encoder progress. Statistics include I/O and pacing;
they are application rates, not isolated codec benchmarks. `--show-bands 1`
prints geometry and serialized WGT gain/priority entries, rather than reproducing
SVT's diagnostic text/table formatting. Exit status is 0 on success, 2 for usage/
configuration, and 1 for I/O/codec failure; SVT's numeric SDK-derived exit values
and logging text are not reproduced.

Decoder `--find-bitstream-header` searches for SOC+CAP. `--force-decode 1` permits
a first-frame fallback from strict framing to the checked frame decoder; errors
remain errors. It can recover a frame with an incorrect declared length when
the codec accepts its actual payload. This is not a promise to reproduce C's
behavior on every malformed stream, and does not disable validation. Forced
recovery buffers the remaining input; it is not an incremental packet path.

The [compatibility assessment](../../../docs/CLI-COMPATIBILITY.md) records the
32 encoder / 13 decoder option inventory and qualifications. Thirteen original
profile/level/colour parser cases have Rust assertions; their mandatory C-control
ledger entries are retained separately. Native command tests cover replay,
Unicode paths, alias protection, packets, header search, forced decode, pacing
and error messages, including an input that becomes empty during replay.
The external CLI gate compares real process output with
frozen C streams and independently decoded C pixels. Native platform receipts
are [recorded separately](../../../docs/CLI-VALIDATION-2026-11-10.md); exact
missing SDK sample-pack scripts remain unqualified.
