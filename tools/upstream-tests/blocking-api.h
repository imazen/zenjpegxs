/* Unpublished fixture transport around blocking codec operations.
 * Every encode/decode uses the real reusable Rust session. The C++ deque adapts
 * the fixture's send/get call shape; it is not evidence of a Rust async queue,
 * callbacks, OS waits, cancellation or backpressure implementation. Packet
 * input is reassembled in safe Rust before the actual frame decoder runs. */
#pragma once
#include <cstring>
#include <deque>
#include "SvtJpegxsEnc.h"
#include "SvtJpegxsDec.h"
#include "rust-kernels.h"

struct RustBlockingSession {
    void* codec=nullptr;
    uint32_t layout[13]{};
    struct Result {svt_jpeg_xs_frame_t frame;SvtJxsErrorType_t status;};
    std::deque<Result> ready;
    bool packet_mode=false,packet_active=false,eoc=false;
    svt_jpeg_xs_frame_t packet_frame{};
};
static inline SvtJxsErrorType_t rust_load_alignment_defaults(uint64_t major,uint64_t minor,
    svt_jpeg_xs_encoder_api_t* enc) {
    auto status=svt_jpeg_xs_encoder_load_default_parameters(major,minor,enc);
    if (!status) enc->input_bit_depth_msb_aligned=xs_rust_alignment_defaults()&1;
    return status;
}
static inline SvtJxsErrorType_t rust_encoder_init(uint64_t major,uint64_t minor,svt_jpeg_xs_encoder_api_t* enc) {
    if (major>SVT_JPEGXS_API_VER_MAJOR || (major==SVT_JPEGXS_API_VER_MAJOR && minor>SVT_JPEGXS_API_VER_MINOR))
        return SvtJxsErrorInvalidApiVersion;
    if (!enc) return SvtJxsErrorBadParameter;
    uint32_t p[]={enc->source_width,enc->source_height,enc->input_bit_depth,uint32_t(enc->colour_format),
        enc->bpp_numerator,enc->bpp_denominator,enc->ndecomp_v,enc->ndecomp_h,enc->slice_height,
        enc->quantization,enc->rate_control_mode,enc->coding_signs_handling,enc->coding_significance,
        enc->coding_vertical_prediction_mode,enc->coding_raw_disable,enc->cap_compat,enc->lossless_enable,
        enc->input_bit_depth_msb_aligned,enc->enable_color_transform,enc->cpu_profile,enc->threads_num,
        enc->slice_packetization_mode,enc->profile_ppih_override,enc->level_plev_override,0};
    auto* state=new RustBlockingSession;
    int32_t status=0;
    state->codec=xs_rust_encoder_new(p,&status,state->layout);
    if (status) {delete state;return static_cast<SvtJxsErrorType_t>(status);}
    enc->private_ptr=state;
    return SvtJxsErrorNone;
}
static inline void rust_encoder_close(svt_jpeg_xs_encoder_api_t* enc) {
    if (!enc || !enc->private_ptr) return;
    auto* state=static_cast<RustBlockingSession*>(enc->private_ptr);
    xs_rust_encoder_free(state->codec);delete state;enc->private_ptr=nullptr;
}
static inline SvtJxsErrorType_t rust_encoder_send(svt_jpeg_xs_encoder_api_t* enc,svt_jpeg_xs_frame_t* frame,uint8_t blocking) {
    if (!enc || !enc->private_ptr || !frame) return SvtJxsErrorBadParameter;
    // Async/packet assertions require their own equivalent API tests, not a
    // successful no-op in this transport.
    if (blocking!=1 || enc->slice_packetization_mode) return SvtJxsErrorUndefined;
    auto* state=static_cast<RustBlockingSession*>(enc->private_ptr);
    const void* sources[4]{};uint32_t strides[4]{},allocations[4]{};
    for (unsigned c=0;c<state->layout[3];c++) {
        sources[c]=frame->image.data_yuv[c];strides[c]=frame->image.stride[c];allocations[c]=frame->image.alloc_size[c];
    }
    auto status=static_cast<SvtJxsErrorType_t>(xs_rust_encoder_encode(state->codec,sources,strides,allocations));
    if (status) return status;
    size_t size=0;const auto* data=xs_rust_encoder_data(state->codec,&size);
    if (!frame->bitstream.buffer || size>frame->bitstream.allocation_size) return SvtJxsErrorBadParameter;
    std::memcpy(frame->bitstream.buffer,data,size);
    auto result=*frame;
    result.bitstream.used_size=size;result.bitstream.last_packet_in_frame=1;
    result.bitstream.ready_to_release=1;result.image.ready_to_release=1;
    state->ready.push_back({result,SvtJxsErrorNone});
    return SvtJxsErrorNone;
}
static inline SvtJxsErrorType_t rust_encoder_get(svt_jpeg_xs_encoder_api_t* enc,svt_jpeg_xs_frame_t* frame,uint8_t blocking) {
    if (!enc || !enc->private_ptr || !frame) return SvtJxsErrorBadParameter;
    if (blocking!=1) return SvtJxsErrorUndefined;
    auto* state=static_cast<RustBlockingSession*>(enc->private_ptr);
    if (state->ready.empty()) return SvtJxsErrorNoErrorEmptyQueue;
    *frame=state->ready.front().frame;const auto status=state->ready.front().status;state->ready.pop_front();return status;
}
static inline void rust_image_config(const uint32_t* words,svt_jpeg_xs_image_config_t* image) {
    std::memset(image,0,sizeof(*image));
    image->width=words[0];image->height=words[1];image->bit_depth=words[2];
    image->components_num=words[3];image->format=static_cast<ColourFormat_t>(words[4]);
    for (unsigned c=0;c<words[3];c++) {
        image->components[c].width=words[5+2*c];image->components[c].height=words[6+2*c];
        image->components[c].byte_size=words[5+2*c]*words[6+2*c]*(words[2]<=8 ? 1:2);
    }
}
static inline SvtJxsErrorType_t rust_probe_proxy(const uint8_t* bytes,size_t size,
    svt_jpeg_xs_image_config_t* image,uint32_t* frame_size,uint32_t fast,proxy_mode_t proxy) {
    if (!bytes || !frame_size) return SvtJxsErrorDecoderInvalidPointer;
    uint32_t words[13]{};
    auto status=static_cast<SvtJxsErrorType_t>(xs_rust_probe(bytes,size,fast,proxy,frame_size,image ? words:nullptr));
    if (!status && image) rust_image_config(words,image);
    return status;
}
static inline SvtJxsErrorType_t rust_probe(const uint8_t* bytes,size_t size,
    svt_jpeg_xs_image_config_t* image,uint32_t* frame_size,uint32_t fast) {
    return rust_probe_proxy(bytes,size,image,frame_size,fast,proxy_mode_full);
}
static inline ColourFormat_t rust_format(uint32_t nc,const uint32_t* sx,const uint32_t* sy) {
    return static_cast<ColourFormat_t>(xs_rust_format(nc,sx,sy));
}
static inline ColourFormat_t rust_rgb_format(ColourFormat_t format,uint8_t cpih) {
    return static_cast<ColourFormat_t>(xs_rust_rgb_format(format,cpih));
}
static inline SvtJxsErrorType_t rust_decoder_init(uint64_t major,uint64_t minor,svt_jpeg_xs_decoder_api_t* dec,
    const uint8_t* bytes,size_t size,svt_jpeg_xs_image_config_t* image) {
    if (major>SVT_JPEGXS_API_VER_MAJOR || (major==SVT_JPEGXS_API_VER_MAJOR && minor>SVT_JPEGXS_API_VER_MINOR))
        return SvtJxsErrorInvalidApiVersion;
    if (!dec || !image || (!bytes && size)) return SvtJxsErrorDecoderInvalidPointer;
    auto* state=new RustBlockingSession;
    int32_t status=0;
    state->codec=xs_rust_decoder_new_mode(bytes,size,dec->threads_num,dec->proxy_mode,
        dec->output_bit_depth_msb_aligned,dec->packetization_mode,&status,state->layout);
    if (status) {delete state;return static_cast<SvtJxsErrorType_t>(status);}
    state->packet_mode=dec->packetization_mode==1;
    dec->private_ptr=state;rust_image_config(state->layout,image);return SvtJxsErrorNone;
}
static inline void rust_decoder_close(svt_jpeg_xs_decoder_api_t* dec) {
    if (!dec || !dec->private_ptr) return;
    auto* state=static_cast<RustBlockingSession*>(dec->private_ptr);
    xs_rust_decoder_free(state->codec);delete state;dec->private_ptr=nullptr;
}
static inline SvtJxsErrorType_t rust_decoder_send(svt_jpeg_xs_decoder_api_t* dec,svt_jpeg_xs_frame_t* frame,uint8_t blocking) {
    if (!dec || !dec->private_ptr || !frame) return SvtJxsErrorDecoderInvalidPointer;
    if (blocking!=1 || dec->packetization_mode) return SvtJxsErrorUndefined;
    if (!frame->bitstream.buffer && frame->bitstream.used_size) return SvtJxsErrorBadParameter;
    auto* state=static_cast<RustBlockingSession*>(dec->private_ptr);
    void* outputs[4]{};uint32_t strides[4]{},allocations[4]{};
    for (unsigned c=0;c<state->layout[3];c++) {
        outputs[c]=frame->image.data_yuv[c];strides[c]=frame->image.stride[c];allocations[c]=frame->image.alloc_size[c];
    }
    auto status=static_cast<SvtJxsErrorType_t>(xs_rust_decoder_decode(state->codec,
        frame->bitstream.buffer,frame->bitstream.used_size,outputs,strides,allocations));
    if (status==SvtJxsErrorBadParameter) return status;
    auto result=*frame;result.bitstream.ready_to_release=1;result.image.ready_to_release=1;
    state->ready.push_back({result,status});return SvtJxsErrorNone;
}
static inline SvtJxsErrorType_t rust_decoder_get(svt_jpeg_xs_decoder_api_t* dec,svt_jpeg_xs_frame_t* frame,uint8_t blocking) {
    if (!dec || !dec->private_ptr || !frame) return SvtJxsErrorDecoderInvalidPointer;
    if (blocking>1) return SvtJxsErrorUndefined;
    auto* state=static_cast<RustBlockingSession*>(dec->private_ptr);
    if (state->ready.empty()) return state->eoc ? SvtJxsDecoderEndOfCodestream:SvtJxsErrorNoErrorEmptyQueue;
    *frame=state->ready.front().frame;const auto status=state->ready.front().status;state->ready.pop_front();return status;
}

static inline SvtJxsErrorType_t rust_decoder_check_image(RustBlockingSession* state,const svt_jpeg_xs_frame_t* frame) {
    void* outputs[4]{};uint32_t strides[4]{},allocations[4]{};
    for (unsigned c=0;c<state->layout[3];c++) {
        outputs[c]=frame->image.data_yuv[c];strides[c]=frame->image.stride[c];allocations[c]=frame->image.alloc_size[c];
    }
    return static_cast<SvtJxsErrorType_t>(xs_rust_decoder_check_output(state->codec,outputs,strides,allocations));
}
static inline void rust_decoder_finish_packet(RustBlockingSession* state) {
    auto result=state->packet_frame;
    void* outputs[4]{};uint32_t strides[4]{},allocations[4]{};
    for (unsigned c=0;c<state->layout[3];c++) {
        outputs[c]=result.image.data_yuv[c];strides[c]=result.image.stride[c];allocations[c]=result.image.alloc_size[c];
    }
    auto status=static_cast<SvtJxsErrorType_t>(xs_rust_decoder_finish_packet(state->codec,outputs,strides,allocations));
    result.bitstream.ready_to_release=1;result.image.ready_to_release=1;
    state->ready.push_back({result,status});state->packet_active=false;
}
static inline SvtJxsErrorType_t rust_decoder_packet(svt_jpeg_xs_decoder_api_t* dec,svt_jpeg_xs_frame_t* frame,uint32_t* consumed) {
    if (!consumed) return SvtJxsErrorBadParameter;
    *consumed=0;
    if (!dec || !dec->private_ptr || !frame) return SvtJxsErrorBadParameter;
    auto* state=static_cast<RustBlockingSession*>(dec->private_ptr);
    if (!state->packet_mode) return SvtJxsErrorUndefined;
    if (state->eoc) return SvtJxsDecoderEndOfCodestream;
    if (!frame->bitstream.used_size) {
        frame->bitstream.ready_to_release=1;return SvtJxsErrorDecoderBitstreamTooShort;
    }
    if (!frame->bitstream.buffer) return SvtJxsErrorBadParameter;
    if (!state->packet_active) {
        auto status=rust_decoder_check_image(state,frame);
        if (status) return status;
    }
    uint8_t complete=0;
    auto status=static_cast<SvtJxsErrorType_t>(xs_rust_decoder_push(state->codec,frame->bitstream.buffer,
        frame->bitstream.used_size,consumed,&complete));
    if (status) return status;
    if (!state->packet_active && *consumed) {state->packet_frame=*frame;state->packet_active=true;}
    frame->bitstream.ready_to_release=1;
    if (!complete) return SvtJxsErrorDecoderBitstreamTooShort;
    rust_decoder_finish_packet(state);return SvtJxsErrorNone;
}
static inline SvtJxsErrorType_t rust_decoder_eoc(svt_jpeg_xs_decoder_api_t* dec) {
    if (!dec || !dec->private_ptr) return SvtJxsErrorDecoderInvalidPointer;
    auto* state=static_cast<RustBlockingSession*>(dec->private_ptr);
    if (state->packet_active) rust_decoder_finish_packet(state);
    state->eoc=true;return SvtJxsErrorNone;
}
