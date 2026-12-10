# Upstream CLI compatibility assessment

Updated 2026-11-10: the Rust `jpegxs-enc` and `jpegxs-dec` applications implement
the registered argument surface. See their [usage and intentional differences](../rust/crates/jpegxs-cli/README.md). Codec parity tests and the private C test
adapter remain distinct from actual CLI execution.

The frontend uses the existing codec for raw frames and concatenated
codestreams. Alternate-codec/container transcoding is deferred. Exact CPU scheduling,
ISA implementation and performance-log values cannot be identical across the
two implementations.

## Compared interfaces

The pinned source is `01bc7cc7123d2e4a3e330632fabec873f3cee62b` (0.10.0).
The current upstream main observed on 2026-11-10 is
[`2dc3564845f7d4377dc550b9b9bba199960d8683`](https://github.com/OpenVisualCloud/SVT-JPEG-XS/commit/2dc3564845f7d4377dc550b9b9bba199960d8683).
Their registered option-name sets match: **32 encoder options and 13 decoder
options, including `--help`**. This is a source-table comparison, not an assertion
that defaults, parsing quirks or output bytes match for every invocation.

Primary sources:

- [Encoder option table and parsing](https://github.com/OpenVisualCloud/SVT-JPEG-XS/blob/2dc3564845f7d4377dc550b9b9bba199960d8683/Source/App/EncApp/EncAppConfig.c)
- [Encoder file/frame loop](https://github.com/OpenVisualCloud/SVT-JPEG-XS/blob/2dc3564845f7d4377dc550b9b9bba199960d8683/Source/App/EncApp/EncAppMain.c)
- [Decoder option table and parsing](https://github.com/OpenVisualCloud/SVT-JPEG-XS/blob/2dc3564845f7d4377dc550b9b9bba199960d8683/Source/App/DecApp/DecParamParser.c)
- [Decoder file/frame/recovery loop](https://github.com/OpenVisualCloud/SVT-JPEG-XS/blob/2dc3564845f7d4377dc550b9b9bba199960d8683/Source/App/DecApp/DecAppMain.c)

`--stat-report` is defined as a macro in the encoder source but is not a
registered option. It is excluded from the 32-option count.


2026-12-09 lane update: audited upstream `ee54e700` adds encoder `--fps N[/D]`
for frame-rate-aware level derivation. The Rust encoder now implements it as a
codestream declaration input, distinct from `--limit-fps` pacing. Automatic
profile/level selection follows the current conformance rules, including
CHigh 444.12; explicit raw/native session construction retains its legacy
sentinel behavior.

## Existing codec controls

| Encoder options | Existing Rust control |
|---|---|
| `-w`, `-h`, `--colour-format`, `--input-depth` | `EncoderConfig::{width,height,format,bit_depth}` |
| `--input-msb-aligned`, `--bpp` | `msb_aligned`, `bpp_numerator/bpp_denominator` |
| `--decomp_v`, `--decomp_h`, `--slice-height` | `decom_v`, `decom_h`, `slice_height` |
| `--quantization`, `--rc` | `quantization`, `rate_control` |
| `--coding-signs`, `--coding-sigf`, `--coding-vpred` | `signs`, `significance`, `vertical_prediction` |
| `--coding-raw`, `--cap-compat` | Inverted `raw_mode_disabled`, `cap_compat` |
| `--color-transform`, `--lossless` | `color_transform`, `lossless` |
| `--stream-profile`, `--stream-level` | checked automatic/explicit profile and level declarations; exact raw session overrides remain available |
| `--profile` | `cpu_profile` (`latency` / `cpu`) |
| `--packetization-mode` | Frame packet ranges or incremental `EncoderSession::packets` |

These are **22 encoder option names backed by existing codec controls**. The
remaining registered options are implemented in the frontend. Decoder `--proxy-mode`, `--output-msb-aligned` and
`--packetization-mode` similarly map to `DecoderConfig` and frame/packet APIs.

Both CLIs also have `--lp` and `--asm`, with these explicit mappings:

- `--lp` is C's thread-scaling parameter, while Rust configures a worker budget.
  C describes zero as its lowest thread count; Rust zero selects available
  native parallelism. Passing the same integer without an explicit CLI policy
  would not preserve those default semantics or C's thread topology. The Rust
  CLI maps zero to one worker and caps positive budgets to available CPUs.
- `--asm` accepts scalar, legacy x86, AVX2, AVX-512, maximum and ARM NEON names/
  aliases. Rust has runtime tiers and scalar fallbacks, rather than every C ISA
  implementation. The CLI uses archmage process-wide token disabling before
  creating workers; AVX2 also disables the GFNI-specific tier. Legacy x86
  ceilings select scalar kernels, with an explanatory message. It does not
  promise identical instructions. AVX-512 generation is a Cargo feature.

## Frontend behavior

The other eight encoder options are `--show-bands`, `-v`, `-i`, `-n`,
`--limit-fps`, `-b`, `--no-progress` and `--help`. The other eight decoder options
are `-v`, `--force-decode`, `-i`, `-n`, `--find-bitstream-header`, `--limit-fps`,
`-o` and `--help`.

The applications implement:

- Raw planar/packed file readers and writers with the same component order and
  high-bit-depth word representation. The library already accepts strided
  samples; file parsing remains outside it.
- Multi-frame encode and concatenated-stream decode, default frame counts,
  seek/rewind behavior when a requested count exceeds the file, optional output
  files, truncated-input handling and output-file errors.
- Decimal/comma BPP parsing, colour/profile/level names and numeric overrides,
  required/duplicate/unknown arguments, stdout/stderr placement, help, progress,
  band diagnostics and exit statuses. Encoder `-h` is height; only `--help` is
  help. `--no-progress` takes a value; decoder header search is a valueless flag.
- Decoder header search and force-decode behavior. C scans for SOC+CAP and can
  bypass its initial whole-frame-size check before attempting decoder init.
  This does not justify bypassing Rust's codec validation. `PacketFramer` is a
  strict framer; it does not implement resynchronization by itself.
- Frame-rate pacing and statistics. Timing values will differ by implementation;
  their definitions and output shape can still be tested.

The inspected C applications are raw-file tools. Neither parser registers an
MP4/Matroska/MPEG-TS demuxer, an RTP receiver, Y4M input or a dedicated stdin/
stdout streaming mode. Those are separate extensions, not prerequisites for
matching this CLI.

## Compatibility gates and remaining qualification

The executables are named `jpegxs-enc` and `jpegxs-dec`, with compatible
SVT arguments and explicit Rust identity in help/version output. Parsing,
filesystem work and reporting stay outside the codec API; no public codec
signatures changed. The CLI reuses frame, packet and framing APIs.

The following distinguish tested compatibility from broader qualification:

1. Freeze each C CLI revision and generate an option inventory that fails on
   unknown additions or removals.
2. Port the 13 original C CLI-parser controls currently retained as mandatory C
   controls, preserving the C assertions and their separate ledger entries
   until actual Rust CLI execution is proved.
3. Run the same valid commands through C and Rust against generated/frozen raw
   input: compare encoded bytes and decoded pixels, including multi-frame,
   packet, proxy, MSB, lossless, profile/level and all supported input formats.
4. Differential-test parser rejections, missing/short files, repeated frame
   requests, decoder header search, force decode and file-write failures. Test
   CPU ceilings and worker-policy mappings separately from byte parity.
5. Run the frontend on native Windows x86-64, macOS ARM64 and Linux. Existing
   library/runtime fixtures are separate evidence. Exact SDK sample-pack shell
   goldens remain an additional gate where their assets are available.

The Linux process gate compares all 38 frozen fixture sets: 150 single-frame
Rust encodes match frozen C bytes, all 38 C CLI encodes match those same frozen
streams, and 400 Rust/C decoder mode/proxy/MSB comparisons match. Changed-content
three-frame encoding, five-frame replay, header search and negative parser
commands have separate controls. Exact current-main behavior for every command,
C logging/exit-value reproduction, malformed-stream recovery equivalence and
missing SDK sample-pack shell goldens remain unqualified. The usage document
identifies intentional numeric-parsing, diagnostics and force-decode differences.

The [native CLI validation](CLI-VALIDATION-2026-11-10.md) records Linux optimized
C process comparisons, native macOS ARM64/Windows x86-64 replay, all CPU-ceiling
spellings, the changing-file regression and exact qualification limits.
