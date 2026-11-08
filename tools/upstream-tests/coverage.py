#!/usr/bin/env python3
"""Account for every registered upstream case, including its parameter value.

The combined executable includes the original tests unchanged. Their XML is the
inventory, so newly added upstream tests cannot disappear behind a Rust filter.
Mappings name exact existing candidates; unknown templates fail closed. This is
assertion/fixture parity accounting, not a claim of 100% Rust line coverage.
"""
import argparse
from collections import Counter
import json
from pathlib import Path
import xml.etree.ElementTree as ET
from source_lock import ROOT, check as check_source_lock
import hashlib


ACCEPTED = frozenset(("mapped", "c-control-passed"))
CONTROL_MANIFEST = json.loads((Path(__file__).parent / "c-control-distinctions.json").read_text())
CONTROL_DISTINCTIONS = {(c["source"], c["case"]): c["reason"] for c in CONTROL_MANIFEST["cases"]}
if len(CONTROL_DISTINCTIONS) != CONTROL_MANIFEST["approved_cases"]:
    raise ValueError("C control distinctions need an explicit reviewed inventory")


def check_control_sources(reference):
    for name, expected in CONTROL_MANIFEST["source_files_sha256"].items():
        if hashlib.sha256((reference / "tests/UnitTests" / name).read_bytes()).hexdigest() != expected:
            raise ValueError(f"C control source changed; review its disposition: {name}")


# source filename -> exact original test-name -> Rust test-name. ISA alternatives
# share vectors/runners; the Rust candidate must exercise its own dispatch tiers.
# Never infer a mapping merely from a new test's suffix or source filename.
BINDINGS = {
    "TestDwtFrame.cc": dict.fromkeys(["TRANSFORM_FRAME_C", "TRANSFORM_FRAME_AVX2", "TRANSFORM_FRAME_AVX512"], "Rust"),
    "TestInvDwtFrame.cc": dict.fromkeys(["TRANSFORM_FRAME_C", "TRANSFORM_FRAME_AVX2", "TRANSFORM_FRAME_AVX512"], "Rust"),
    "TestDwtIdwt.cc": {
        "VERTICAL_DWT_AVX512": "RustForwardV", "HORIZONTAL_DWT_AVX512": "RustForwardH",
        "VERTICAL_IDWT_AVX2": "RustInverseV", "HORIZONTAL_IDWT_AVX2": "RustInverseH",
        "VERTICAL_ALL_C": "RustRoundTripV", "HORIZONTAL_ALL_C": "RustRoundTripH",
    },
    "TestIDWT53.cc": {"vertical_AVX2": "RustVertical", "horizontal_AVX2": "RustHorizontal",
        "DISABLED_speed_vertical_AVX2":"RustRepeatedVertical",
        "DISABLED_speed_horizontal_AVX2":"RustRepeatedHorizontal"},
    "TestQuant.cc": dict.fromkeys([
        "corectness_test_c", "corectness_test_sse41", "corectness_test_avx2",
        "corectness_test_avx512", "corectness_test_neon"], "Rust"),
    "TestDequant.cc": {
        "Uniform_SSE4_1": "RustUniform", "Uniform_AVX512": "RustUniform", "Uniform_NEON": "RustUniform",
        "Deadzone_SSE4_1": "RustDeadzone", "Deadzone_AVX512": "RustDeadzone", "Deadzone_NEON": "RustDeadzone",
        "DISABLED_speed_SSE4_1":"RustRepeated", "DISABLED_speed_NEON":"RustRepeated",
    },
    "TestDwtLine.cc": dict.fromkeys(["C", "AVX2", "AVX512", "NEON"], "Rust"),
    "TestDwtVerticalLine.cc": dict.fromkeys(["C", "AVX2", "AVX512", "NEON"], "Rust"),
    "TestIdwtLine.cc": {
        "lf16_hf16_C": "Rust16", "lf16_hf16_NEON": "Rust16",
        "lf32_hf16_C": "Rust32", "lf32_hf16_NEON": "Rust32",
        **dict.fromkeys(["C", "AVX2", "AVX512", "NEON"], "Rust"),
        **dict.fromkeys(["recalc_C", "recalc_AVX2", "recalc_AVX512", "recalc_NEON"], "RustRecalc"),
    },
    # The fixture classname further disambiguates these ordinary ISA names.
    "TestNlt.cc": {},
    "TestUnPack.cc": dict.fromkeys([
        "unpack_data_C", "unpack_data_AVX2", "unpack_data_AVX2_BMI2", "unpack_data_AVX512", "unpack_data_NEON"], "Rust"),
    "TestReateControl.cc": {n: "Rust_" + n for n in [
        "EqualSimple", "NotEqualBiggerSimple", "NotEqualBiggerInvalidSimple", "NotEqualSmallerSimple",
        "NotEqualSmallerInvalidSimple", "EqualFull", "NotEqualSmallerFull", "NotEqualBiggerFull"]},
    "TestBitstreamReadWrite.cc": {n: "Rust_" + n for n in ["read_4_bits", "update_N_bits"]},
    "TestDecoder.cc": {},
}

DECODER_HELPERS = [
    "Bitstream_NULL_valgrind", "Bitstream_ZeroAlloc_valgrind", "Bitstream_1_Correct_valgrind",
    "Bitstream_1_TruncationSize", "Bitstream_1_TruncationBufferFillZero", "Bitstream_1_TruncationBufferFillOne",
    "Bitstream_1_TruncationBufferCut_valgrind", "Bitstream_Corruprion_xor_bytes_valgrind",
    "Bitstream_Corruprion_xor_bits_valgrind", "Bitstream_Corruprion_max_bits_valgrind",
]
BINDINGS["TestDecoder.cc"] = {f"{n}_{tier}": "Rust_" + n for n in DECODER_HELPERS for tier in ["C", "AVX2", "AVX512"]}

NLT_CLASSES = ["image_shift", "test_inverse_sign", "Nlt_Linear_Input_8bit", "Nlt_Linear_Input_16bit",
               "Nlt_Linear_Input_16bit_MSB", "Nlt_Linear_Output_16bit_MSB"]
CLASS_BINDINGS = {("TestNlt.cc", cls, tier): "Rust" for cls in NLT_CLASSES for tier in ["AVX2", "AVX512", "NEON"]}


# Every entry below names a binding verified against the unchanged upstream
# body. New upstream tests are not accepted by filename or a suffix convention.
BINDINGS["TestMctEnc.cc"] = {"ForwardRctIsExactInverseOfDecoderInverseRct": ["RustForward", "RustInverse"]}
BINDINGS["TestPi.cc"] = {n:"Rust_"+n for n in ["Topology_Tests_resolutions","Topology_Tests420_5_2",
    "Invalid_SliceHeight","proxy_mode_sampling_support","proxy_mode_resolutions"]}
BINDINGS["TestGcStageProcess.cc"] = {
    "gc_stage_scalar_avx2":"RustGcli", "gc_stage_scalar_avx512":"RustGcli",
    "gc_stage_scalar_loop_neon":"RustGcliGroups",
    **dict.fromkeys(["gc_precinct_sigflags_max_c","gc_precinct_sigflags_max_sse41",
                     "gc_precinct_sigflags_max_neon"],"RustSignificance"),
}
BINDINGS["TestPack.cc"] = {"AVX2":"Rust","AVX512":"Rust","C":"Rust","NEON":"Rust",
    "AVX2_BMI2":"Rust", "data_single_group_sse_matches_c":"RustSingle",
    "matches_vlc_encode_pack_bits":"Rust","load_reversed_and_nibble":"RustSignNibble"}
# AVX2/AVX512 names in vpred-cost fixtures have a different meaning; bind by
# fixture, overriding the single/group packer aliases above only where reviewed.
for cls in ["rate_control_calc_vpred_cost_nosigf_","rate_control_calc_vpred_cost_sigf_nosigf_"]:
    for tier in ["AVX2","AVX512"]:
        CLASS_BINDINGS[("TestPack.cc",cls,tier)] = None
for tier in ["C","NEON","AVX2","AVX512"]:
    CLASS_BINDINGS[("TestReateControl.cc","gc_histogram_16",tier)] = "Rust"
for cls,tier in [("Nlt_Linear_Output_8bit","8AVX2"),("Nlt_Linear_Output_16bit","AVX2"),
                 ("Nlt_Inverse_Transform_Line_16bit_MSB","QuadraticAndExtended")]:
    CLASS_BINDINGS[("TestNlt.cc",cls,tier)] = "Rust"
for n in ["bit_writer_matches_write_N_bits","nibble_writer_matches_write_4_bits_align4",
          "nibble_writer_batches_match_single_nibbles"]:
    CLASS_BINDINGS[("TestBitstreamReadWrite.cc","BitstreamWriteAccumulators",n)] = "Rust_"+n
BINDINGS["TestLossless.cc"] = {n:"Rust_"+n for n in ["EncodeDecodeBitExact",
    "MultipleFramesDifferentCompressibilityBitExactAndVariableSize",
    "NonPrecinctAlignedHeightDoesNotOverflowSliceWindow",
    "AdversarialCheckerboardAtMaxDecompositionDoesNotOverflowCoefficients",
    "RawDisableAdversarialNoiseDoesNotExceedWorstCaseBound","NoiseFitsWorstCaseBoundAndIsBitExact"]}
BINDINGS["TestProfileLevel.cc"] = {n:"Rust_"+n for n in ["Yuv420","Yuv422LowBitDepthIsMain422",
    "Yuv422HighBitDepthFallsBackToMain444","Gray400","Yuv444PlanarAndPacked","FourComponents","Yuv422Alpha",
    "LosslessForcesMls12RegardlessOfColourFormat","NeverReturnsZero","SmallResolutionIs1k1","FullHdIs2k1",
    "Uhd4kIs4k1","Square4096PicksHigherThroughput4k3","Uhd8kIs8k1","HugeResolutionFallsBackToUnrestrictedLevel",
    "SublevelBucketsPickSmallestBoundThatCovers","LosslessForcesUnrestrictedSublevelRegardlessOfBpp",
    "AutoDerivedYuv422MatchesDerivationFunction","AutoDerivedYuv420MatchesDerivationFunction",
    "AutoDerivedYuv444_12bitMatchesDerivationFunction","ProfileOverrideIsUsedVerbatim","LevelOverrideIsUsedVerbatim",
    "LevelOverrideCanExplicitlyForceUnrestricted"]}
BINDINGS["TestProfileLevel.cc"]["DecodesSuccessfully"] = "Rust"
BINDINGS["TestFourComponentAlpha.cc"] = {n:"Rust_"+n for n in [
    "Yuv422AlphaOddWidthRejected","Yuv444EvenOrOddWidthAccepted","Yuv444FourComponents",
    "Yuv422Alpha","UnrecognizedSamplingShapeIsInvalid","EncodesSuccessfully",
    "DecodesSuccessfullyAndReportsCorrectFormat","MutatedCompsNumRejected"]}
BINDINGS["TestMsbAligned.cc"] = {n:"Rust_"+n for n in ["EncodeMsbDecodeMsbRoundTrip",
    "MsbAndLsbInputProduceIdenticalBitstream","DefaultIsZeroAndUnchanged","RejectsInvalidValues"]}
BINDINGS["TestColorTransform.cc"] = {n:"Rust_"+n for n in [
    "MultipleFramesWithDifferentContentEachDecodePlausibly",
    "PlanarRgbWithoutTransformIsIdenticalToPlanarYuv444","DecoderReportsRgbOnlyForCpih1",
    "GetSingleFrameSizeReportsSameFormatAsDecoderInit","RgbFormatMapping",
    "EncodeDecodeSignalsCpihAndIsVisuallyPlausible"]}
BINDINGS["TestFormatConvert.cc"] = {"AVX2":"Rust","AVX512":"Rust"}
BINDINGS["TestVariableLengthCoding.cc"] = {"VariableLenghtCoding":["RustEncode","RustDecode"]}
BINDINGS["TestVariableLengthCoding.cc"]["DISABLED_VariableLenghtCodingPrintMatrix"]="RustPrintMatrix"
for family in ["unpack_pred_zero_gclis_no_significance","unpack_pred_zero_gclis_significance",
               "unpack_verical_pred_gclis_no_significance","unpack_verical_pred_gclis_significance"]:
    for suffix in ["compare_old","invalid_Read_FF","11_short_bitstream_error"]:
        name=family+"_"+suffix
        BINDINGS["TestVariableLengthCoding.cc"][name]="Rust_"+name
BINDINGS["TestVariableLengthCoding.cc"]["unpack_pred_zero_gclis_no_significance_run_vs_c"] = \
    "Rust_unpack_pred_zero_gclis_no_significance_run_vs_c"
BINDINGS["TestBitstreamReadWrite.cc"]["read_to_first_negative_bit"] = "Rust_read_to_first_negative_bit"
BINDINGS["TestSliceSync.cc"]={"MultithreadedDecodeBitExact":"Rust"}
BINDINGS["TestApiValidation.cc"]={n:"Rust_"+n for n in [
    "InvalidSlicePacketizationModeReturnsError","SingleComponentFormatsReturnError",
    "WidthAbove65535ReturnsError","HeightAbove65535ReturnsError","MaximumWidthAndHeightInitialize",
    "ColorTransformRequiresLowLatencyProfileReturnsError",
    "ColorTransformWithCpuProfileRejectedEvenWhenNdecompVZeroForcesLowLatency",
    "ColorTransformRequiresPlanar444FormatReturnsError","ColorTransformRejectsPlanarYuv444",
    "ColorTransformRejectsDeprecatedYuv444OrRgb","ColorTransformRejectsPlanarRgba",
    "PlanarRgbAndRgbaWithoutColorTransformInitialize","LosslessRejectsMsbAlignedInput",
    "LosslessRejectsSlicePacketizationMode","LosslessRejectsRctAboveBitDepth12",
    "LosslessAcceptsRctAtBitDepth12","LosslessAcceptsPlainConfiguration","LosslessRejectsZeroResolution",
    "PackedInputRejectsBufferShorterThanLastRow8Bit","PackedInputRejectsBufferShorterThanLastRow10Bit",
    "StrideOverflowRejected","PackedStrideOverflowRejected","CpuProfileStrideAbove65535",
    "InvalidProxyModeReturnsError","CoeffSizeOverflowReturnsError","ByteSizeOverflowReturnsError",
    "PlanarRgbMatchesPlanarYuv444Layout"]}
# Only the encoder stride fixture is bound above; the decoder fixture with the
# same name has its own transport and output-buffer contract.
CLASS_BINDINGS[("TestApiValidation.cc","DecoderFrameMode","StrideOverflowRejected")]="Rust_StrideOverflowRejected"
CLASS_BINDINGS[("TestApiValidation.cc","DecoderPacketMode","StrideOverflowRejected")]="Rust_StrideOverflowRejected"
for n in ["planes_word_matches_reference","nonempty_mask_matches_reference",
          "groups_masked_matches_reference","data_groups_sse_matches_reference"]:
    BINDINGS["TestPack.cc"][n]="Rust_"+n
for cls,tier in [("rate_control_calc_vpred_cost_nosigf_","AVX2"),
                 ("rate_control_calc_vpred_cost_nosigf_","AVX512"),
                 ("rate_control_calc_vpred_cost_sigf_nosigf_","AVX512")]:
    CLASS_BINDINGS[("TestPack.cc",cls,tier)]="Rust"
for n in ["unpack_sign","load_nibbles_matches_one_nibble","svt_first_set_bit",
          "vlc_leading_run","budget_precheck_does_not_wrap","single_group_plane_read_is_bounded","safe_byte_count"]:
    BINDINGS["TestUnPack.cc"][n]="Rust_"+n
BINDINGS["TestUnPack.cc"]["unpack_data_common"]="Rust"
BINDINGS["TestPackUnpackHelpers_avx512.cc"]={n:"Rust_"+n for n in [
    "avx512_matches_sse_and_reference","matches_reference","matches_pack_groups_masked"]}
BINDINGS["TestSample.cc"]={"sample_test":"Rust_sample_test"}
for name in ["unpack_data_out_of_range_gcli","unpack_data_out_of_range_gcli_NEON"]:
    BINDINGS["TestUnPack.cc"][name]=["RustOutOfRangeScalar","RustCorruptLaneControl"]
BINDINGS["TestUnPack.cc"]["AVX512_matches_AVX2"]=["RustScalarContract"]
FIXED_BINDINGS={
    ("TestDecoderSliceSize.cc","FrameAndPacketMode/DecoderSliceSize","ValidStreamLogsNoSizeWarning/0"):
        ("DecoderSliceSize","RustFrameContract"),
    ("TestDecoderSliceSize.cc","FrameAndPacketMode/DecoderSliceSize","ValidStreamLogsNoSizeWarning/1"):
        ("DecoderSliceSize","RustPacketContract"),
}
PACKET_CASES={
    "DecoderInit":["InvalidPacketizationModeReturnsError","LosslessRejectsPacketizationMode"],
    "DecoderFrameMode":["SendPacketReturnsError","NullBitstreamBufferReturnsError"],
    "DecoderPacketMode":["LcodSmallerThanHeaderDoesNotStall","NullBitstreamBufferReturnsError",
        "CloseWithPartiallySentFrameDoesNotHang","CloseWithQueuedSlicesDoesNotHang",
        "EocAfterPartiallySentFrameDeliversErrorFrame","StrideOverflowRejected","NullImagePlaneRejected"],
}
for fixture,names in PACKET_CASES.items():
    for name in names:CLASS_BINDINGS[("TestApiValidation.cc",fixture,name)]="Rust_"+name
CLASS_BINDINGS[("TestApiValidation.cc","DecoderInit","NullBitstreamReturnsError")]="Rust_NullBitstreamReturnsError"


def properties(case):
    return {p.get("name"): p.get("value") for p in case.findall("./properties/property")}


def candidate(case):
    # File provenance distinguishes adapters from a future upstream test whose
    # name happens to contain Rust. Legacy receipts are recognized as candidates
    # but fail the proof checks below until rerun with current instrumentation.
    source = Path(case.get("file", ""))
    if source.name.startswith("Test"):
        return False
    return properties(case).get("xs_backend") == "rust" or (
        "Rust" in case.get("name", "") and
        ("upstream-tests" in source.parts or source.name.startswith("Rust")))


def receipt(case):
    props = properties(case)
    if props.get("xs_backend") != "rust":
        return "rust-missing-backend-receipt"
    for key in ("xs_rust_calls", "xs_dispatch_permutations"):
        try:
            count = int(props.get(key, "0"))
        except ValueError:
            return "rust-invalid-receipt"
        if count <= 0:
            return "rust-empty-receipt"
    return "mapped"


def audit(xml, supplements=()):
    cases = list(ET.parse(xml).getroot().iter("testcase"))
    rust = {}
    controls = {}
    for path in (xml, *supplements):
        for c in ET.parse(path).getroot().iter("testcase"):
            if candidate(c):
                key = (c.get("classname"), c.get("name"))
                previous = rust.get(key)
                if previous is not None and previous.get("value_param") != c.get("value_param"):
                    raise ValueError(f"Conflicting parameter receipts for {key}")
                rust[key] = c
            else:
                identity=(Path(c.get("file", "")).name,c.get("classname")+"."+c.get("name"))
                # Inventory entries are not execution proof. A later inventory
                # must not replace an actual result supplied by the caller.
                if c.get("status")=="run":
                    previous=controls.get(identity)
                    if previous is not None and previous.get("value_param")!=c.get("value_param"):
                        raise ValueError(f"Conflicting C control parameters for {identity}")
                    controls[identity]=c
    ledger = []
    for case in cases:
        if candidate(case):
            continue
        source = Path(case.get("file", "")).name
        name, slash, parameter = case.get("name").partition("/")
        fixture = case.get("classname")
        binding = CLASS_BINDINGS.get((source, fixture, name), BINDINGS.get(source, {}).get(name))
        fixed=FIXED_BINDINGS.get((source,fixture,case.get("name")))
        if fixed:binding=fixed[1]
        record = {"source": source, "case": fixture + "." + case.get("name"), "status": "unmapped"}
        distinction=CONTROL_DISTINCTIONS.get((source,record["case"]))
        if distinction:
            record["distinction"]=distinction
            control=controls.get((source,record["case"]))
            record["status"]="c-control-not-executed"
            if control is not None:
                if case.get("value_param")!=control.get("value_param"):
                    record["status"]="c-control-parameter-mismatch"
                elif control.find("failure") is not None:
                    record["status"]="c-control-failed"
                elif control.find("skipped") is not None:
                    record["status"]="c-control-not-executed"
                elif properties(control).get("xs_backend") not in (None,"c"):
                    record["status"]="c-control-invalid-backend"
                else:
                    record["status"]="c-control-passed"
            ledger.append(record)
            continue
        if binding:
            bindings = [binding] if isinstance(binding,str) else binding
            keys = [(fixture, b + (slash + parameter if slash else "")) for b in bindings]
            if fixed:keys=[fixed]
            record["rust_cases"] = [f"{f}.{n}" for f,n in keys]
            record["status"] = "mapped"
            for key in keys:
                counterpart = rust.get(key)
                if counterpart is None:
                    record["status"] = "missing-rust-case"
                elif case.get("value_param") != (properties(counterpart).get("xs_original_parameter") if fixed else counterpart.get("value_param")):
                    record["status"] = "parameter-mismatch"
                elif counterpart.get("status") != "run" or counterpart.find("skipped") is not None:
                    record["status"] = "rust-not-executed"
                elif counterpart.find("failure") is not None:
                    record["status"] = "rust-failed"
                else:
                    record["status"] = receipt(counterpart)
                    if fixed and properties(counterpart).get("xs_child_rust_decode_frames")!="3":
                        record["status"]="missing-child-decode-proof"
                    if fixed and record["status"]=="mapped":
                        expected="3" if parameter=="1" else "0"
                        if properties(counterpart).get("xs_child_packet_decode_calls")!=expected:
                            record["status"]="missing-child-packet-proof"
                        try:
                            slices=int(properties(counterpart).get("xs_child_packet_slice_calls","-1"))
                        except ValueError:
                            slices=-1
                        if (parameter=="1" and slices<3) or (parameter=="0" and slices!=0):
                            record["status"]="missing-child-packet-proof"
                    if source=="TestApiValidation.cc" and name in PACKET_CASES.get(fixture,[]) and record["status"]=="mapped":
                        proof=properties(counterpart)
                        record["transport"]="incremental slice decoding into caller-owned strips"
                        try:
                            calls=int(proof.get("xs_packet_decode_calls","-1"))
                            slices=int(proof.get("xs_packet_slice_calls","-1"))
                        except ValueError:
                            calls=-1
                            slices=-1
                        if proof.get("xs_packet_transport")!="incremental-slice-reconstruction" or calls<0 or slices<0:
                            record["status"]="missing-packet-transport-proof"
                if record["status"] != "mapped":
                    break
            if source=="TestPack.cc" and name=="load_reversed_and_nibble":
                record["c_only_assertion"]="C SIMD register lane reversal"
                record["rust_numeric_assertion"]="first sign nibble from actual group writer"
                if record["status"]=="mapped":
                    proof=properties(rust[keys[0]])
                    if any(proof.get(k)!=record[k] for k in ("c_only_assertion","rust_numeric_assertion")):
                        record["status"]="missing-representation-distinction-proof"
            if source=="TestUnPack.cc" and name in (
                    "unpack_data_out_of_range_gcli","unpack_data_out_of_range_gcli_NEON","AVX512_matches_AVX2"):
                record["contract"]="reviewed scalar-C corrupt-input parity; vector-C differs"
                witness=rust.get(("unpack_data_test","RustCorruptLaneControl"))
                if record["status"]=="mapped":
                    if witness is None or witness.get("status")!="run" or witness.find("failure") is not None or witness.find("skipped") is not None or receipt(witness)!="mapped":
                        record["status"]="corruption-contract-missing-proof"
                        ledger.append(record)
                        continue
                    proof=properties(witness)
                    expected={"corruption_contract":"scalar-c","scalar_c":"65532,65532,65532,65532,",
                              "vector_c":"65532,65533,65533,65533,","rust":"65532,65532,65532,65532,"}
                    if any(proof.get(key)!=value for key,value in expected.items()):
                        record["status"]="corruption-contract-missing-proof"
        ledger.append(record)
    return ledger


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("xml", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--reference", type=Path, default=ROOT / "reference/SVT-JPEG-XS")
    parser.add_argument("--rust-xml", type=Path, action="append", default=[],
                        help="Supplementary Rust receipts from the same locked upstream revision")
    parser.add_argument("--allow-incomplete", action="store_true", help="Report progress without declaring parity")
    args = parser.parse_args()
    check_source_lock(args.reference)
    check_control_sources(args.reference)
    if args.output.exists():
        raise SystemExit("Choose a fresh ledger output; existing results are preserved")
    ledger = audit(args.xml, args.rust_xml)
    summary = dict(Counter(r["status"] for r in ledger))
    args.output.write_text(json.dumps({"summary": summary, "cases": ledger}, indent=2) + "\n")
    print(json.dumps(summary, sort_keys=True))
    missing = Counter(r["source"] for r in ledger if r["status"] not in ACCEPTED)
    for source, count in sorted(missing.items()):
        print(f"{source}: {count} cases still require passing assertions or execution proof")
    if missing and not args.allow_incomplete:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
