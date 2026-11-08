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
    "TestIDWT53.cc": {"vertical_AVX2": "RustVertical", "horizontal_AVX2": "RustHorizontal"},
    "TestQuant.cc": dict.fromkeys([
        "corectness_test_c", "corectness_test_sse41", "corectness_test_avx2",
        "corectness_test_avx512", "corectness_test_neon"], "Rust"),
    "TestDequant.cc": {
        "Uniform_SSE4_1": "RustUniform", "Uniform_AVX512": "RustUniform", "Uniform_NEON": "RustUniform",
        "Deadzone_SSE4_1": "RustDeadzone", "Deadzone_AVX512": "RustDeadzone", "Deadzone_NEON": "RustDeadzone",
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
    for path in (xml, *supplements):
        for c in ET.parse(path).getroot().iter("testcase"):
            if candidate(c):
                key = (c.get("classname"), c.get("name"))
                previous = rust.get(key)
                if previous is not None and previous.get("value_param") != c.get("value_param"):
                    raise ValueError(f"Conflicting parameter receipts for {key}")
                rust[key] = c
    ledger = []
    for case in cases:
        if candidate(case):
            continue
        source = Path(case.get("file", "")).name
        name, slash, parameter = case.get("name").partition("/")
        fixture = case.get("classname")
        binding = CLASS_BINDINGS.get((source, fixture, name), BINDINGS.get(source, {}).get(name))
        record = {"source": source, "case": fixture + "." + case.get("name"), "status": "unmapped"}
        if binding:
            key = (fixture, binding + (slash + parameter if slash else ""))
            counterpart = rust.get(key)
            record["rust_case"] = key[0] + "." + key[1]
            if counterpart is None:
                record["status"] = "missing-rust-case"
            elif case.get("value_param") != counterpart.get("value_param"):
                record["status"] = "parameter-mismatch"
            elif counterpart.get("status") != "run" or counterpart.find("skipped") is not None:
                record["status"] = "rust-not-executed"
            elif counterpart.find("failure") is not None:
                record["status"] = "rust-failed"
            else:
                record["status"] = receipt(counterpart)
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
    if args.output.exists():
        raise SystemExit("Choose a fresh ledger output; existing results are preserved")
    ledger = audit(args.xml, args.rust_xml)
    summary = dict(Counter(r["status"] for r in ledger))
    args.output.write_text(json.dumps({"summary": summary, "cases": ledger}, indent=2) + "\n")
    print(json.dumps(summary, sort_keys=True))
    missing = Counter(r["source"] for r in ledger if r["status"] != "mapped")
    for source, count in sorted(missing.items()):
        print(f"{source}: {count} cases still require verified Rust coverage")
    if missing and not args.allow_incomplete:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
