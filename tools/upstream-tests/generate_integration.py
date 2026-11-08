"""Original blocking integration assertions with actual Rust codec sessions."""
from pathlib import Path
import re
import sys
from generate import extract,notice,initialized_descriptors
from generate_colour import clone

CODEC_BINDINGS={
    "svt_jpeg_xs_encoder_init":"rust_encoder_init",
    "svt_jpeg_xs_encoder_close":"rust_encoder_close",
    "svt_jpeg_xs_encoder_send_picture":"rust_encoder_send",
    "svt_jpeg_xs_encoder_get_packet":"rust_encoder_get",
    "svt_jpeg_xs_decoder_init":"rust_decoder_init",
    "svt_jpeg_xs_decoder_close":"rust_decoder_close",
    "svt_jpeg_xs_decoder_send_frame":"rust_decoder_send",
    "svt_jpeg_xs_decoder_get_frame":"rust_decoder_get",
    "svt_jpeg_xs_decoder_send_packet":"rust_decoder_packet",
    "svt_jpeg_xs_decoder_send_eoc":"rust_decoder_eoc",
}


def renamed_helper(source,pattern,bindings):
    body=initialized_descriptors(extract(source,pattern))
    for old,new in bindings.items():
        body=re.sub(r"\b"+re.escape(old)+r"\b",new,body)
    return body


def lossless(reference,output):
    source=(reference/"tests/UnitTests/TestLossless.cc").read_text(encoding="utf-8-sig")
    text=[notice(source),'#include "TestLossless.cc"','#include "blocking-api.h"']
    names=[("LosslessDepthFormat","EncodeDecodeBitExact",True),
        ("Lossless","MultipleFramesDifferentCompressibilityBitExactAndVariableSize",False),
        ("Lossless","NonPrecinctAlignedHeightDoesNotOverflowSliceWindow",False),
        ("Lossless","AdversarialCheckerboardAtMaxDecompositionDoesNotOverflowCoefficients",False),
        ("Lossless","RawDisableAdversarialNoiseDoesNotExceedWorstCaseBound",False),
        ("LosslessNarrow","NoiseFitsWorstCaseBoundAndIsBitExact",True)]
    for suite,name,parameterized in names:
        text.append(clone(source,suite,name,"Rust_"+name,CODEC_BINDINGS,parameterized))
    (output/"RustLossless.cc").write_text("\n\n".join(text)+"\n")


def profile(reference,output):
    source=(reference/"tests/UnitTests/TestProfileLevel.cc").read_text(encoding="utf-8-sig")
    text=[notice(source),'#include "TestProfileLevel.cc"','#include "blocking-api.h"',
        renamed_helper(source,r"^std::vector<uint8_t> encode_single_frame\(",
            CODEC_BINDINGS | {"encode_single_frame":"rust_encode_single_frame"}),''' 
struct RustSimple {uint32_t verbose;void* state;};
struct RustSimpleState {
    void* decoder=nullptr;uint32_t layout[13]{};
    std::vector<uint8_t> planes[4];
};
static SvtJxsErrorType_t rust_simple_alloc(RustSimple* d,const uint8_t* bytes,size_t size) {
    auto* s=new RustSimpleState;int32_t status=0;
    s->decoder=xs_rust_decoder_new(bytes,size,1,0,0,&status,s->layout);
    if (status) {delete s;return static_cast<SvtJxsErrorType_t>(status);}
    for (unsigned c=0;c<s->layout[3];c++) s->planes[c].resize((size_t)s->layout[5+2*c]*s->layout[6+2*c]*(s->layout[2]<=8 ? 1:2));
    d->state=s;return SvtJxsErrorNone;
}
static SvtJxsErrorType_t rust_simple_frame(RustSimple* d,const uint8_t* bytes,size_t size) {
    auto* s=static_cast<RustSimpleState*>(d->state);
    void* outputs[4]{};uint32_t strides[4]{},allocations[4]{};
    for (unsigned c=0;c<s->layout[3];c++) {
        outputs[c]=s->planes[c].data();strides[c]=s->layout[5+2*c];allocations[c]=s->planes[c].size();
    }
    return static_cast<SvtJxsErrorType_t>(xs_rust_decoder_decode(s->decoder,bytes,size,outputs,strides,allocations));
}
static void rust_simple_free(RustSimple* d) {
    auto* s=static_cast<RustSimpleState*>(d->state);xs_rust_decoder_free(s->decoder);delete s;d->state=nullptr;
}
''']
    for suite in ["StreamProfileDerivation","StreamLevelDerivation","StreamProfileLevelEncodeIntegration"]:
        for name in re.findall(r"^TEST\("+suite+r",\s*(\w+)\)",source,re.M):
            text.append(clone(source,suite,name,"Rust_"+name,{
                "derive_stream_profile_ppih":"xs_rust_profile","derive_stream_level_plev":"xs_rust_level",
                "encode_single_frame":"rust_encode_single_frame"}))
    text.append(clone(source,"StreamProfileLevelDecodeStillWorks","DecodesSuccessfully","Rust",{
        "encode_single_frame":"rust_encode_single_frame","DecoderSimple_t":"RustSimple",
        "decoder_simple_alloc":"rust_simple_alloc","decoder_simple_get_frame":"rust_simple_frame",
        "decoder_simple_free":"rust_simple_free"},True))
    (output/"RustProfile.cc").write_text("\n\n".join(text)+"\n")


def alpha(reference,output):
    source=(reference/"tests/UnitTests/TestFourComponentAlpha.cc").read_text(encoding="utf-8-sig")
    bindings=CODEC_BINDINGS | {"encode_single_frame":"rust_encode_single_frame",
        "svt_jpeg_xs_get_format_from_params":"rust_format",
        "svt_jpeg_xs_decoder_get_single_frame_size":"rust_probe"}
    text=[notice(source),'#include "TestFourComponentAlpha.cc"','#include "blocking-api.h"',
        renamed_helper(source,r"^std::vector<uint8_t> encode_single_frame\(",bindings)]
    for macro,suite,name in re.findall(r"^(TEST(?:_P)?)\((\w+),\s*(\w+)\)",source,re.M):
        body=clone(source,suite,name,"Rust_"+name,bindings,macro=="TEST_P")
        if suite=="FourComponentEncodeParam":
            old='GTEST_SKIP() << "vertical decomposition must not exceed horizontal (pre-existing, unrelated rule)";'
            if old not in body:raise ValueError("Original invalid-decomposition exclusion changed")
            body=body.replace(old,'''SvtJxsErrorType_t invalid_result=SvtJxsErrorNone;
                rust_encode_single_frame(64,64,8,format,decomp_h,decomp_v,4,&invalid_result);
                EXPECT_EQ(invalid_result,SvtJxsErrorBadParameter);
                ::testing::Test::RecordProperty("original_geometry_excluded","true");
                return;''')
        text.append(body)
    (output/"RustAlpha.cc").write_text("\n\n".join(text)+"\n")


def msb(reference,output):
    source=(reference/"tests/UnitTests/TestMsbAligned.cc").read_text(encoding="utf-8-sig")
    bindings=CODEC_BINDINGS | {"encode_single_frame":"rust_encode_single_frame",
        "decode_single_frame":"rust_decode_single_frame"}
    text=[notice(source),'#include "TestMsbAligned.cc"','#include "blocking-api.h"',
        renamed_helper(source,r"^std::vector<uint8_t> encode_single_frame\(",bindings),
        renamed_helper(source,r"^svt_jpeg_xs_image_buffer_t \*decode_single_frame\(",bindings)]
    for name in re.findall(r"^TEST\(MsbAligned,\s*(\w+)\)",source,re.M):
        b=bindings.copy()
        if name=="DefaultIsZeroAndUnchanged":
            b["svt_jpeg_xs_encoder_load_default_parameters"]="rust_load_alignment_defaults"
        body=clone(source,"MsbAligned",name,"Rust_"+name,b)
        if name=="DefaultIsZeroAndUnchanged":
            old="memset(&dec, 0, sizeof(dec));"
            if old not in body:raise ValueError("MSB default assertion fixture changed")
            body=body.replace(old,old+"\n dec.output_bit_depth_msb_aligned=(xs_rust_alignment_defaults()>>1)&1;")
        text.append(body)
    (output/"RustMsb.cc").write_text("\n\n".join(text)+"\n")


def colour(reference,output):
    source=(reference/"tests/UnitTests/TestColorTransform.cc").read_text(encoding="utf-8-sig")
    bindings=CODEC_BINDINGS | {"encode_444_frame":"rust_encode_444_frame",
        "decoder_init_format":"rust_decoder_init_format",
        "svt_jpeg_xs_get_rgb_format":"rust_rgb_format",
        "svt_jpeg_xs_decoder_get_single_frame_size_with_proxy":"rust_probe_proxy",
        "svt_jpeg_xs_decoder_get_single_frame_size":"rust_probe"}
    text=[notice(source),'#include "TestColorTransform.cc"','#include "blocking-api.h"',
        renamed_helper(source,r"^std::vector<uint8_t> encode_444_frame\(",bindings),
        renamed_helper(source,r"^ColourFormat_t decoder_init_format\(",bindings)]
    for macro,suite,name in re.findall(r"^(TEST(?:_P)?)\((\w+),\s*(\w+)\)",source,re.M):
        text.append(clone(source,suite,name,"Rust_"+name,bindings,macro=="TEST_P"))
    (output/"RustColour.cc").write_text("\n\n".join(text)+"\n")


def slice_sync(reference,output):
    source=(reference/"tests/UnitTests/TestSliceSync.cc").read_text(encoding="utf-8-sig")
    bindings=CODEC_BINDINGS | {"svt_jpeg_xs_decoder_init":"rust_deadline_init",
        "svt_jpeg_xs_decoder_close":"rust_deadline_close",
        "svt_jpeg_xs_decoder_send_frame":"rust_deadline_send",
        "svt_jpeg_xs_decoder_get_frame":"rust_deadline_get"}
    text=[notice(source),'#include "TestSliceSync.cc"','#include "async-decoder.h"',
        clone(source,"SliceSyncLastSlice","MultithreadedDecodeBitExact","Rust",bindings,True)]
    (output/"RustSliceSync.cc").write_text("\n\n".join(text)+"\n")


if __name__ == "__main__":
    reference,output=map(Path,sys.argv[1:])
    lossless(reference,output)
    profile(reference,output)
    alpha(reference,output)
    msb(reference,output)
    colour(reference,output)
    slice_sync(reference,output)
