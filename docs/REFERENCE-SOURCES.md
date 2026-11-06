# Reference source inventory

Pinned SVT-JPEG-XS revision: `01bc7cc7123d2e4a3e330632fabec873f3cee62b`.
This lists every C/C++/assembly source shipped in the pinned tree, including files outside the library.
“Translated” describes implementation; measured gates and remaining limits are in [PORTING.md](../PORTING.md).
C-specific asynchronous queues, allocation and logging ABIs are replaced by the Rust synchronous facade.

| Source | Rust destination | Status / scope |
|---|---|---|
| `Source/App/Common/SemaphoreApp.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `Source/App/DecApp/DecAppMain.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `Source/App/DecApp/DecParamParser.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `Source/App/EncApp/EncAppConfig.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `Source/App/EncApp/EncAppMain.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `Source/App/SampleDecoder/main.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `Source/App/SampleEncoder/main.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `Source/Lib/Common/ASM_AVX2/empty.c` | — | Build placeholder or assembler support; no codec behavior to port |
| `Source/Lib/Common/ASM_SSE2/PictureOperators_SSE2.asm` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Common/ASM_SSE2/empty.c` | — | Build placeholder or assembler support; no codec behavior to port |
| `Source/Lib/Common/ASM_SSE2/x64inc.asm` | — | Build placeholder or assembler support; no codec behavior to port |
| `Source/Lib/Common/Codec/EncDec.c` | pi | Truncation and coding constants |
| `Source/Lib/Common/Codec/ImageBuffer.c` | types | Strided caller-owned planes replace C allocations |
| `Source/Lib/Common/Codec/Pi.c` | pi | Picture/precinct/band geometry |
| `Source/Lib/Common/Codec/ProfileLevelNames.c` | profile | Profile/level validation; C display strings omitted |
| `Source/Lib/Common/Codec/SvtLog.c` | — | C logging ABI omitted |
| `Source/Lib/Common/Codec/SvtUtility.c` | integer operations / alloc | C allocation macros replaced by Rust ownership |
| `Source/Lib/Common/Codec/Threads/SvtMalloc.c` | alloc | C allocator/object ABI omitted |
| `Source/Lib/Common/Codec/Threads/SvtThreads.c` | std::thread | C thread ABI replaced by scoped workers |
| `Source/Lib/Common/Codec/Threads/SystemResourceManager.c` | encoder / decoder | C queue ABI replaced by synchronous frame ownership |
| `Source/Lib/Common/Codec/common_dsp_rtcd.c` | kernels | C global dispatch replaced by attune runtime selection |
| `Source/Lib/Decoder/ASM_AVX2/Dwt53Decoder_AVX2.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Decoder/ASM_AVX2/Mct_avx2.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Decoder/ASM_AVX2/NltDec_AVX2.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Decoder/ASM_AVX2/UnPack_avx2.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Decoder/ASM_AVX512/Dequant_avx512.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Decoder/ASM_AVX512/Mct_avx512.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Decoder/ASM_AVX512/NltDec_avx512.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Decoder/ASM_AVX512/UnPack_avx512.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Decoder/ASM_AVX512/idwt-avx512.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Decoder/ASM_NEON/Dequant_neon.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Decoder/ASM_NEON/Idwt_neon.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Decoder/ASM_NEON/UnPack_neon.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Decoder/ASM_SSE4_1/Dequant_SSE4.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Decoder/Codec/BitstreamReader.c` | reader | Translated bit/nibble readers |
| `Source/Lib/Decoder/Codec/DecHandle.c` | decoder | Configuration and lifetime translated; C queue ABI omitted |
| `Source/Lib/Decoder/Codec/DecThreadFinal.c` | decoder | Overlap/final reconstruction order translated |
| `Source/Lib/Decoder/Codec/DecThreadInit.c` | decoder | Frame walk and slice extent checks translated |
| `Source/Lib/Decoder/Codec/DecThreadSlice.c` | decoder | Unpack/reconstruction work translated |
| `Source/Lib/Decoder/Codec/DecThreads.c` | decoder | Rust scoped workers replace C thread wrappers |
| `Source/Lib/Decoder/Codec/Decoder.c` | decoder | Two-phase decode with C non-sync recalc ordering |
| `Source/Lib/Decoder/Codec/Dequant.c` | quant | Signed GCLI interpretation and dequantization |
| `Source/Lib/Decoder/Codec/DwtDecoder.c` | idwt / kernels | Inverse wavelet branches/recalc translated |
| `Source/Lib/Decoder/Codec/Idwt.c` | idwt / kernels | Inverse lifting translated |
| `Source/Lib/Decoder/Codec/Mct.c` | mct / kernels | RCT and Star-Tetrix translated; determinate special gate passes |
| `Source/Lib/Decoder/Codec/NltDec.c` | nlt | Linear/quadratic/extended translated; determinate special gate passes |
| `Source/Lib/Decoder/Codec/Packing.c` | unpack | Scalar VLC paths, precinct packets and signs |
| `Source/Lib/Decoder/Codec/ParseHeader.c` | header | Marker parsing and probing |
| `Source/Lib/Decoder/Codec/Precinct.c` | unpack | Owned coefficient/GCLI rings |
| `Source/Lib/Decoder/Codec/UnpackShared.c` | unpack | Scalar unary decoding; unused C placeholder omitted |
| `Source/Lib/Decoder/Codec/decoder_dsp_rtcd.c` | kernels | C global dispatch replaced by attune runtime selection |
| `Source/Lib/Encoder/ASM_AVX2/Dwt_AVX2.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_AVX2/NltEnc_avx2.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_AVX2/Pack_avx2.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_AVX2/Quant_avx2.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_AVX2/RateControl_avx2.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_AVX512/Enc_avx512.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_AVX512/Pack_avx512.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_AVX512/Quant_avx512.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_NEON/Dwt_neon.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_NEON/GcStage_neon.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_NEON/NltEnc_neon.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_NEON/Pack_neon.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_NEON/Quant_neon.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_NEON/RateControl_neon.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_SSE2/ASM_SSE2.asm` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_SSE2/empty.c` | — | Build placeholder or assembler support; no codec behavior to port |
| `Source/Lib/Encoder/ASM_SSE4_1/Quant_sse4_1.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/ASM_SSE4_1/group_coding_sse4_1.c` | kernels / scalar entropy loops | ISA implementation replaced by attune/magetypes or scalar equivalent; x86 and native ARM C-tier/frame gates pass |
| `Source/Lib/Encoder/Codec/BinarySearch.c` | binary_search | Release binary search translated |
| `Source/Lib/Encoder/Codec/BitstreamWriter.c` | writer | Translated bounded writers |
| `Source/Lib/Encoder/Codec/Dwt.c` | dwt / kernels | Lifting with explicit C temporary offsets |
| `Source/Lib/Encoder/Codec/DwtInput.c` | dwt | Packed/planar/MSB scaling and 13-row RCT ring |
| `Source/Lib/Encoder/Codec/DwtStageProcess.c` | dwt / encoder | LowCpu V1/V2 dedicated component arena and C rotation/offsets; profile/reuse gate passes |
| `Source/Lib/Encoder/Codec/EncHandle.c` | encoder | Configuration validation and slice budgets |
| `Source/Lib/Encoder/Codec/FinalStageProcess.c` | encoder | Lossless compaction, EOC, Lcod patch |
| `Source/Lib/Encoder/Codec/GcStageProcess.c` | dwt | GCLI/significance and low-latency transforms |
| `Source/Lib/Encoder/Codec/InitStageProcess.c` | encoder | Synchronous frame setup replaces queue stage |
| `Source/Lib/Encoder/Codec/MctEnc.c` | kernels / dwt | Forward RCT |
| `Source/Lib/Encoder/Codec/NltEnc.c` | kernels / dwt | Linear input scaling |
| `Source/Lib/Encoder/Codec/PackHeaders.c` | header | Marker writers |
| `Source/Lib/Encoder/Codec/PackIn.c` | encoder / pack | Frame/slice input ownership |
| `Source/Lib/Encoder/Codec/PackOut.c` | encoder | Synchronous output owns codestream and slice ranges |
| `Source/Lib/Encoder/Codec/PackPrecinct.c` | pack | Packet, entropy and sign coding |
| `Source/Lib/Encoder/Codec/PackStageProcess.c` | encoder / pack | Slice rate allocation and packing |
| `Source/Lib/Encoder/Codec/PiEnc.c` | pi_enc | Encoder band layout |
| `Source/Lib/Encoder/Codec/PictureControlSet.c` | encoder | Owned Rust frame state replaces C object wrapper |
| `Source/Lib/Encoder/Codec/PreRcStageProcess.c` | rc / encoder | Precinct rate allocation |
| `Source/Lib/Encoder/Codec/PrecinctEnc.c` | rc | Owned band/cache/rate state |
| `Source/Lib/Encoder/Codec/ProfileLevel.c` | profile | Profile/level selection |
| `Source/Lib/Encoder/Codec/Quant.c` | quant | Dead-zone/uniform quantization |
| `Source/Lib/Encoder/Codec/QuantStageProcess.c` | quant / pack | Quantize before packet writing |
| `Source/Lib/Encoder/Codec/RateControl.c` | rc | Release cache traversal; direct cost sums replace histogram LUT |
| `Source/Lib/Encoder/Codec/WeightTable.c` | weights / weight_tables | Exact tables and weight recalculation |
| `Source/Lib/Encoder/Codec/encoder_dsp_rtcd.c` | kernels | C global dispatch replaced by attune runtime selection |
| `ffmpeg-plugin/libsvtjpegxsdec.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `ffmpeg-plugin/libsvtjpegxsenc.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `mtl-plugin/src/st22_svt_jpeg_xs_config.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `mtl-plugin/src/st22_svt_jpeg_xs_plugin.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `mtl-plugin/tests/tools/config_test.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `mtl-plugin/tests/tools/frame_tool.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/FuzzyTests/decoder.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/FuzzyTests/encoder.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/CodeDeprecated.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/DecoderSimple.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/SampleFramesData.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestApiValidation.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestBitstreamReadWrite.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestColorTransform.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestDecoder.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestDecoderSliceSize.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestDequant.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestDwtFrame.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestDwtIdwt.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestDwtLine.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestDwtVerticalLine.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestFormatConvert.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestFourComponentAlpha.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestGcStageProcess.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestIDWT53.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestIdwtLine.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestInvDwtFrame.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestLossless.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestMctEnc.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestMsbAligned.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestNlt.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestPack.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestPi.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestProfileLevel.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestQuant.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestReateControl.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestSample.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestSliceSync.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestStreamProfileLevelCli.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestSvtLog.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestTimedWait.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestTimedWaitEncoder.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestUnPack.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/TestVariableLengthCoding.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/UnitTest_AVX512/CodeDeprecated-avx512.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `tests/UnitTests/UnitTest_AVX512/TestPackUnpackHelpers_avx512.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/cpuinfo/deps/clog/src/clog.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/cpuinfo/src/api.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/cpuinfo/src/init.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/cpuinfo/src/x86/isa.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/cpuinfo/src/x86/linux/init.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/cpuinfo/src/x86/mach/x86_mach_init.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/cpuinfo/src/x86/vendor.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/cpuinfo/src/x86/windows/init.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/cpuinfo/src/x86/x86_init.c` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/src/gmock-all.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/src/gmock-cardinalities.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/src/gmock-internal-utils.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/src/gmock-matchers.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/src/gmock-spec-builders.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/src/gmock.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/src/gmock_main.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock-actions_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock-cardinalities_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock-function-mocker_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock-internal-utils_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock-matchers-arithmetic_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock-matchers-comparisons_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock-matchers-containers_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock-matchers-misc_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock-more-actions_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock-nice-strict_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock-port_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock-pp-string_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock-pp_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock-spec-builders_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock_all_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock_ex_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock_leak_test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock_link2_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock_link_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock_output_test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock_stress_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googlemock/test/gmock_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/samples/sample1.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/samples/sample10_unittest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/samples/sample1_unittest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/samples/sample2.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/samples/sample2_unittest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/samples/sample3_unittest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/samples/sample4.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/samples/sample4_unittest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/samples/sample5_unittest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/samples/sample6_unittest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/samples/sample7_unittest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/samples/sample8_unittest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/samples/sample9_unittest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/src/gtest-all.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/src/gtest-assertion-result.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/src/gtest-death-test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/src/gtest-filepath.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/src/gtest-matchers.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/src/gtest-port.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/src/gtest-printers.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/src/gtest-test-part.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/src/gtest-typed-test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/src/gtest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/src/gtest_main.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-break-on-failure-unittest_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-catch-exceptions-test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-color-test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-death-test-test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-death-test_ex_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-env-var-test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-failfast-unittest_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-filepath-test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-filter-unittest_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-global-environment-unittest_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-list-tests-unittest_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-listener-test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-message-test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-options-test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-output-test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-param-test-invalid-name1-test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-param-test-invalid-name2-test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-param-test-test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-param-test2-test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-port-test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-printers-test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-setuptestsuite-test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-shuffle-test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-test-part-test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-throw-on-failure-test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/googletest-uninitialized-test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest-typed-test2_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest-typed-test_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest-unittest-api_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_all_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_assert_by_exception_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_dirs_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_environment_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_help_test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_list_output_unittest_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_main_unittest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_no_test_unittest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_pred_impl_unittest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_premature_exit_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_prod_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_repeat_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_skip_in_environment_setup_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_skip_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_sole_header_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_stress_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_test_macro_stack_footprint_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_testbridge_test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_throw_on_failure_ex_test.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_unittest.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_xml_outfile1_test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_xml_outfile2_test_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/gtest_xml_output_unittest_.cc` | — | Upstream application/test/third-party build support; not part of product library port |
| `third_party/googletest-1.14.0/googletest/test/production.cc` | — | Upstream application/test/third-party build support; not part of product library port |

Inventory: 256 source files. Regenerate the file list with `rg --files reference/SVT-JPEG-XS -g "*.c" -g "*.asm" -g "*.cc" -g "*.cpp"`.
