"""Original VLC/GCLI values, budgets, corruption and output assertions."""
from pathlib import Path
import re
import sys
from generate import notice
from generate_colour import clone


def generate(reference,output):
    source=(reference/"tests/UnitTests/TestVariableLengthCoding.cc").read_text(encoding="utf-8-sig")
    text=[notice(source),'#include "TestVariableLengthCoding.cc"','#include "vlc.h"']
    text.append(clone(source,"VLC","VariableLenghtCoding","RustEncode",{
        "vlc_encode":"rust_vlc_encode","vlc_encode_get_bits":"xs_rust_vlc_bits",
        "vlc_encode_pack_bits":"rust_vlc_pack","vlc_encode_simple":"rust_vlc_simple"}))
    text.append(clone(source,"VLC","VariableLenghtCoding","RustDecode",{
        "vlc_decoder_old":"rust_vlc_decode","vlc_decoder_vertical_old":"rust_vlc_decode",
        "vlc_decoder_pred_zero_old":"rust_vlc_zero_decode"}))
    text.append(clone(source,"VLC","DISABLED_VariableLenghtCodingPrintMatrix","RustPrintMatrix",{
        "vlc_encode":"rust_vlc_encode","vlc_encode_get_bits":"xs_rust_vlc_bits",
        "vlc_encode_pack_bits":"rust_vlc_pack","vlc_encode_simple":"rust_vlc_simple"}))
    bindings={"unpack_pred_zero_gclis_no_significance":"rust_gcli_zero",
        "unpack_pred_zero_gclis_significance":"rust_gcli_zero_sig",
        "unpack_verical_pred_gclis_no_significance":"rust_gcli_vertical",
        "unpack_verical_pred_gclis_significance":"rust_gcli_vertical_sig"}
    for family in bindings:
        for suffix in ["compare_old","invalid_Read_FF","11_short_bitstream_error"]:
            name=family+"_"+suffix
            body=clone(source,"VLC",name,"Rust_"+name,bindings)
            if suffix=="invalid_Read_FF":
                # Original invalid-code fixtures leave the candidate output
                # allocation uninitialized and assert errors only. Initialize
                # the private Rust staging rows without reading that storage;
                # keep every original bitstream, loop and assertion unchanged.
                body=body.replace("XS_RUST_CHECK(",'''XS_RUST_CHECK(
                    RustPreviousRows output_initialization(false);
                    ::testing::Test::RecordProperty("original_output_uninitialized","true");''',1)
            text.append(body)
    name="unpack_pred_zero_gclis_no_significance_run_vs_c"
    body=clone(source,"VLC",name,"Rust_"+name,{})
    pattern=r"\s*const CPU_FLAGS required = [^;]+;\s*if \(\(get_cpu_flags\(\) & required\) != required\)\s*{\s*GTEST_SKIP\(\);\s*}"
    body,count=re.subn(pattern,"",body,count=1)
    if count!=1:raise ValueError("Original ISA-specific VLC exclusion changed")
    # C scalar remains the independent first-pass oracle; Rust is the candidate.
    body=body.replace("ret[pass] = unpack_pred_zero_gclis_no_significance(",
                      "ret[pass] = (pass ? rust_gcli_zero : unpack_pred_zero_gclis_no_significance)(")
    if "pass ? rust_gcli_zero" not in body:raise ValueError("VLC comparison binding changed")
    text.append(body)
    (output/"RustVlc.cc").write_text("\n\n".join(text)+"\n")


if __name__ == "__main__":
    generate(*map(Path,sys.argv[1:]))
