# Select automatic profiles from the finalized encoder configuration

Automatic Ppih selection currently considers only format, precision and lossless
mode. It can declare Main with two vertical levels, select a named profile for
9/11/13/14-bit input, and declare Main/High while signalling per-packet raw mode.
A defined codepoint alone does not establish membership in that profile.

Select after the geometry and syntax flags are finalized. Valid raw-disabled,
16-row lossy configurations use Main at V0/V1 and High at V2. Unsupported named
profile combinations use Unrestricted (0), preserving their ability to encode.
MLS.12 is limited to its applicable discrete precisions and raw-mode setting.
Long-header enforcement also falls back to Unrestricted. Explicit nonzero
profile overrides remain verbatim. The public ABI and zero auto-selection
sentinel are unchanged; auto-selection can itself emit zero.

Independent references:

- ISO/IEC 21122-2:2024 A.2.1 and Table A.1, Main profile restrictions:
  [standard](https://www.iso.org/standard/85250.html),
  [ISO preview text](https://standards.iteh.ai/catalog/standards/iso/9b3ad91a-5b37-4ed7-879a-01418e4c5a4c/iso-iec-21122-2-2024).
- [Official ISO/IEC 21122-5 edition-3 software](https://standards.iso.org/iso-iec/21122/-5/ed-3/en/ISO_IEC_21122-5_ED-3.zip),
  archive SHA256 `36efc26b92a09b7447bc6e580c902d5c19ee9e919b324609768e390d38621835`:
  `libjxs/public/libjxs.h:89–101` defines Unrestricted as 0 and distinct MLS.16;
  `libjxs/src/xs_config.c:117–153` contains Main/High/MLS parameter rows;
  `xs_config_validate` checks vertical limits and header enforcement.

ISO/IEC 21122-2:2022 Tables A.3/A.4 are independently readable in the
[ISO preview text](https://standards.iteh.ai/catalog/standards/iso/60dea5a5-f603-4f3c-a248-c1f7ecdf151d/iso-iec-21122-2-2022).
The guard conservatively preserves their Rl=0 and 16-row restrictions for MLS.12.
The edition-3 software MLS default Rl=1 is not treated as a normative restriction. The patch
does not claim to qualify the complete temporal decoder-buffer model.

Against current base `4d7e116c3ef259529a0917060e5b113834ed4894`, new constraint
regressions fail before correction. After correction, 476 accepted format/depth/
vertical/lossless/raw configurations and 112 explicit invalid configurations
pass. An additional 476 auto-versus-legacy-explicit stream pairs preserve every
byte outside Ppih and every active decoded sample. Nonstandard slices and
verbatim explicit overrides have separate checks. No reconstruction correction
or optimization is included in this series.

High 420.12 and the zero Unrestricted codepoint also have direct normative
anchors: ISO/IEC 21122-2:2022/Amd 1:2022, A.2.1 replacement Table A.3 and
A.2.2 replacement Table A.7 ([ISO amendment preview](https://cdn.standards.iteh.ai/samples/84584/0f72bf975aac40449c334ec3334ed42c/ISO-IEC-21122-2-2022-Amd-1-2022.pdf)).
These confirm the High 420.12 precision set, V1/V2, Rl=0, 16-row slices,
and Unrestricted Ppih=0 without inferring normative permission from defaults.

Validation:

```sh
cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DBUILD_TESTING=ON
cmake --build build -j4
Bin/Release/SvtJpegxsUnitTests --gtest_filter='AutomaticProfileConstraints.*:StreamProfile*:StreamLevel*:ProfileLevel*'
```

All 42 selected tests pass. The three previous default-header assertions are
corrected to Unrestricted; separate positive encoded-header regressions retain
Main/High coverage. Existing candidate-helper expectations and explicit-override
semantics remain intact. A separate driver links to the unmodified edition-3
ISO decoder and validates/decodes all 476 final automatic streams; every active
decoded sample agrees with SVT. The full SVT unit inventory and native
Windows/ARM execution were not rerun for this focused proposal.

The exact final 42-test selection has seven failures with the same regression
files on unmodified upstream, and zero after correction. Replayable independent
ISO decoder drivers and instructions are included in
[tests/reference](https://github.com/lilith/SVT-JPEG-XS/tree/e15eb08ea5cf59608f380ea2c67d4832052073f9/tests/reference).
Prepared series: `2c479dd3` plus replay-driver commit `e15eb08e`.
