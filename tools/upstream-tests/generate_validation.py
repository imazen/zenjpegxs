"""Original representable configuration and buffer validation contracts.

C ABI versions/null-object guards and C allocators have separate ledger
entries. Packet bindings identify private complete-frame reassembly explicitly;
these bindings exercise actual Rust codec sessions.
"""
from pathlib import Path
import re
import sys
from generate import notice
from generate_colour import clone
from generate_integration import CODEC_BINDINGS, renamed_helper


def generate(reference,output):
    source=(reference/"tests/UnitTests/TestApiValidation.cc").read_text(encoding="utf-8-sig")
    helpers=["init_encoder_with_size","check_packed_alloc_size","check_encoder_stride_overflow",
             "encode_cpu_profile_with_stride","load_rct_test_encoder","get_frame_with_timeout"]
    bindings=CODEC_BINDINGS | {name:"rust_"+name for name in helpers}
    text=[notice(source),'#include "TestApiValidation.cc"','#include "blocking-api.h"']
    for name in helpers:
        text.append(renamed_helper(source,r"^static (?:void|SvtJxsErrorType_t) "+name+r"\(",bindings))
    text.append(renamed_helper(source,r"^static void check_decoder_image_rejected\(",
        CODEC_BINDINGS|{"check_decoder_image_rejected":"rust_check_decoder_image_rejected"}))
    text.append(clone(source,"DecoderFrameMode","StrideOverflowRejected","Rust_StrideOverflowRejected",
        {"check_decoder_image_rejected":"rust_check_decoder_image_rejected"}))
    text.append('''
// This fixture asks whether RGB and planar YUV have the same layout and
// encoded length. Obtain both from actual Rust sessions and encoded frames;
// no C configuration-size calculation stands in for Rust metadata.
static SvtJxsErrorType_t rust_layout_by_encoding(uint64_t,uint64_t,
    svt_jpeg_xs_encoder_api_t* config,svt_jpeg_xs_image_config_t* image,uint32_t* bytes) {
    auto encoder=*config;encoder.private_ptr=nullptr;
    auto status=rust_encoder_init(SVT_JPEGXS_API_VER_MAJOR,SVT_JPEGXS_API_VER_MINOR,&encoder);
    if (status) return status;
    auto* state=static_cast<RustBlockingSession*>(encoder.private_ptr);
    rust_image_config(state->layout,image);
    std::vector<uint8_t> planes[4];const void* sources[4]{};
    uint32_t strides[4]{},allocations[4]{};
    for (unsigned c=0;c<image->components_num;c++) {
        planes[c].resize(image->components[c].byte_size);
        sources[c]=planes[c].data();strides[c]=image->components[c].width;allocations[c]=planes[c].size();
    }
    status=static_cast<SvtJxsErrorType_t>(xs_rust_encoder_encode(state->codec,sources,strides,allocations));
    if (!status) {size_t length=0;xs_rust_encoder_data(state->codec,&length);*bytes=length;}
    rust_encoder_close(&encoder);return status;
}
''')
    text.append(clone(source,"EncoderImageConfig","PlanarRgbMatchesPlanarYuv444Layout",
        "Rust_PlanarRgbMatchesPlanarYuv444Layout",bindings|{
            "svt_jpeg_xs_encoder_get_image_config":"rust_layout_by_encoding"}))
    encoder_init=["InvalidSlicePacketizationModeReturnsError","SingleComponentFormatsReturnError",
        "WidthAbove65535ReturnsError","HeightAbove65535ReturnsError","MaximumWidthAndHeightInitialize",
        "ColorTransformRequiresLowLatencyProfileReturnsError",
        "ColorTransformWithCpuProfileRejectedEvenWhenNdecompVZeroForcesLowLatency",
        "ColorTransformRequiresPlanar444FormatReturnsError","ColorTransformRejectsPlanarYuv444",
        "ColorTransformRejectsDeprecatedYuv444OrRgb","ColorTransformRejectsPlanarRgba",
        "PlanarRgbAndRgbaWithoutColorTransformInitialize","LosslessRejectsMsbAlignedInput",
        "LosslessRejectsSlicePacketizationMode","LosslessRejectsRctAboveBitDepth12",
        "LosslessAcceptsRctAtBitDepth12","LosslessAcceptsPlainConfiguration","LosslessRejectsZeroResolution"]
    send=["PackedInputRejectsBufferShorterThanLastRow8Bit","PackedInputRejectsBufferShorterThanLastRow10Bit",
          "StrideOverflowRejected","PackedStrideOverflowRejected","CpuProfileStrideAbove65535"]
    for suite,names in [("EncoderInit",encoder_init),("EncoderSendPicture",send),
                        ("DecoderInit",["InvalidProxyModeReturnsError","NullBitstreamReturnsError"])]:
        for name in names:
            text.append(clone(source,suite,name,"Rust_"+name,bindings))
    for suite,names in [
        ("DecoderInit",["InvalidPacketizationModeReturnsError","LosslessRejectsPacketizationMode"]),
        ("DecoderFrameMode",["SendPacketReturnsError","NullBitstreamBufferReturnsError"]),
        ("DecoderPacketMode",["LcodSmallerThanHeaderDoesNotStall","NullBitstreamBufferReturnsError",
            "CloseWithPartiallySentFrameDoesNotHang","CloseWithQueuedSlicesDoesNotHang",
            "EocAfterPartiallySentFrameDeliversErrorFrame","StrideOverflowRejected","NullImagePlaneRejected"]),
    ]:
        for name in names:
            body=clone(source,suite,name,"Rust_"+name,bindings|{
                "check_decoder_image_rejected":"rust_check_decoder_image_rejected"})
            body=body.replace("XS_RUST_CHECK(",'''XS_RUST_CHECK(
                const auto before_packet_decode=xs_rust_packet_calls();
                const auto before_packet_slices=xs_rust_packet_slices();
                ::testing::Test::RecordProperty("xs_packet_transport","incremental-slice-reconstruction");''',1)
            suffix='''
                ::testing::Test::RecordProperty("xs_packet_decode_calls",
                    std::to_string(xs_rust_packet_calls()-before_packet_decode));
                ::testing::Test::RecordProperty("xs_packet_slice_calls",std::to_string(xs_rust_packet_slices()-before_packet_slices));
            );
            }'''
            if not body.endswith(");\n}"):raise ValueError("Clone callback boundary changed")
            text.append(body[:-4]+suffix)
    text.append('''
static void rust_expect_init_rejected(const std::vector<uint8_t>& bitstream,const char* message) {
    // Retain the independent C rejection and logger assertions verbatim.
    // Rust has typed errors and no equivalent global C logging callback.
    expect_init_rejected(bitstream,message);
    ASSERT_FALSE(::testing::Test::HasFatalFailure());
    svt_jpeg_xs_decoder_api_t dec{};dec.threads_num=1;
    svt_jpeg_xs_image_config_t layout{};
    const auto status=rust_decoder_init(SVT_JPEGXS_API_VER_MAJOR,SVT_JPEGXS_API_VER_MINOR,
        &dec,bitstream.data(),bitstream.size(),&layout);
    if (status==SvtJxsErrorNone) rust_decoder_close(&dec);
    EXPECT_EQ(status,SvtJxsErrorDecoderInvalidBitstream);
    EXPECT_EQ(dec.private_ptr,nullptr);
    ::testing::Test::RecordProperty("c_only_assertion","logger diagnostic wording");
}
''')
    for name in ["CoeffSizeOverflowReturnsError","ByteSizeOverflowReturnsError"]:
        text.append(clone(source,"DecoderInit",name,"Rust_"+name,{
            "expect_init_rejected":"rust_expect_init_rejected"}))
    (output/"RustValidation.cc").write_text("\n\n".join(text)+"\n")
    source=(reference/"tests/UnitTests/TestDecoderSliceSize.cc").read_text()
    helper=renamed_helper(source,r"^int decode_with_warnings\(",CODEC_BINDINGS|{
        "decode_with_warnings":"rust_decode_with_warnings"})
    body=clone(source,"DecoderSliceSize","ValidStreamLogsNoSizeWarning","RustFrameContract",
        {"decode_with_warnings":"rust_decode_with_warnings","ChildResult":"RustChildResult"},True)
    body=body.replace("TEST_P(DecoderSliceSize, RustFrameContract)","TEST(DecoderSliceSize, RustFrameContract)")
    body=body.replace("GetParam()","static_cast<uint8_t>(0)")
    replacements={
        "ASSERT_EQ(bitstreams.size(), 3u);":'''ASSERT_EQ(bitstreams.size(), 3u);
    uint32_t frame_size=0;
    ASSERT_EQ(rust_probe(bitstreams[0].data(),bitstreams[0].size(),nullptr,&frame_size,0),SvtJxsErrorNone);
    ::testing::Test::RecordProperty("xs_original_parameter",::testing::PrintToString(packetization_mode));''',
        "result.frames_ok = rust_decode_with_warnings(bitstreams, packetization_mode);":'''
        const auto before_decode=xs_rust_frame_calls(1);
        const auto before_packet=xs_rust_packet_calls();
        const auto before_slices=xs_rust_packet_slices();
        result.frames_ok = rust_decode_with_warnings(bitstreams, packetization_mode);
        result.decode_frames=xs_rust_frame_calls(1)-before_decode;
        result.packet_frames=xs_rust_packet_calls()-before_packet;
        result.packet_slices=xs_rust_packet_slices()-before_slices;''',
        "EXPECT_EQ(result.size_warnings, 0);":'''EXPECT_EQ(result.size_warnings, 0);
    EXPECT_EQ(result.decode_frames,3u);
    EXPECT_EQ(result.packet_frames,packetization_mode ? 3u:0u);
    if(packetization_mode) EXPECT_GE(result.packet_slices,3u); else EXPECT_EQ(result.packet_slices,0u);
    ::testing::Test::RecordProperty("xs_child_packet_slice_calls",std::to_string(result.packet_slices));
    ::testing::Test::RecordProperty("xs_child_rust_decode_frames",std::to_string(result.decode_frames));
    ::testing::Test::RecordProperty("xs_child_packet_decode_calls",std::to_string(result.packet_frames));
    ::testing::Test::RecordProperty("xs_packet_transport",packetization_mode ? "incremental-slice-reconstruction":"whole-frame");
    ::testing::Test::RecordProperty("c_only_assertion","global logger callback; Rust has typed errors");'''}
    for old,new in replacements.items():
        if old not in body:raise ValueError(f"Original slice fixture changed: {old}")
        body=body.replace(old,new,1)
    text=[notice(source),'#include "TestDecoderSliceSize.cc"','#include "blocking-api.h"',
        '#ifndef _WIN32',helper,
        'struct RustChildResult {int frames_ok;int size_warnings;uint64_t decode_frames;uint64_t packet_frames;uint64_t packet_slices;};',body,
        body.replace("RustFrameContract","RustPacketContract").replace("static_cast<uint8_t>(0)","static_cast<uint8_t>(1)"),
        '#endif']
    (output/"RustSliceSize.cc").write_text("\n\n".join(text)+"\n")


if __name__=="__main__":generate(*map(Path,sys.argv[1:]))
