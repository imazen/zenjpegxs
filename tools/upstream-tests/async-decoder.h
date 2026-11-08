/* Private deadline transport for the original slice-sync fixture. A future
 * runs the actual reusable Rust decoder, preserving the fixture's nonblocking
 * poll and timeout. This does not implement a shipped asynchronous codec API. */
#pragma once
#include <future>
#include "blocking-api.h"

struct RustDeadlineDecoder {
    RustBlockingSession* session;
    std::deque<std::shared_future<RustBlockingSession::Result>> pending;
    std::shared_future<RustBlockingSession::Result> previous;
};
static inline SvtJxsErrorType_t rust_deadline_init(uint64_t major,uint64_t minor,
    svt_jpeg_xs_decoder_api_t* dec,const uint8_t* bytes,size_t size,svt_jpeg_xs_image_config_t* image) {
    auto status=rust_decoder_init(major,minor,dec,bytes,size,image);
    if (status) return status;
    dec->private_ptr=new RustDeadlineDecoder{static_cast<RustBlockingSession*>(dec->private_ptr),{}, {}};
    return SvtJxsErrorNone;
}
static inline SvtJxsErrorType_t rust_deadline_send(svt_jpeg_xs_decoder_api_t* dec,
    svt_jpeg_xs_frame_t* frame,uint8_t blocking) {
    if (!dec || !dec->private_ptr || !frame) return SvtJxsErrorDecoderInvalidPointer;
    if (blocking!=1) return SvtJxsErrorUndefined;
    auto* state=static_cast<RustDeadlineDecoder*>(dec->private_ptr);
    auto codec=*dec;codec.private_ptr=state->session;
    auto input=*frame;
    const auto previous=state->previous;
    auto result=std::async(std::launch::async,[codec,input,previous]() mutable {
        // Reusable decoder access remains exclusive across submitted frames.
        if (previous.valid()) previous.wait();
        auto status=rust_decoder_send(&codec,&input,1);
        RustBlockingSession::Result result{input,status};
        if (!status) result.status=rust_decoder_get(&codec,&result.frame,1);
        return result;
    }).share();
    state->pending.push_back(result);state->previous=result;
    return SvtJxsErrorNone;
}
static inline SvtJxsErrorType_t rust_deadline_get(svt_jpeg_xs_decoder_api_t* dec,
    svt_jpeg_xs_frame_t* frame,uint8_t blocking) {
    if (!dec || !dec->private_ptr || !frame) return SvtJxsErrorDecoderInvalidPointer;
    auto* state=static_cast<RustDeadlineDecoder*>(dec->private_ptr);
    if (state->pending.empty()) return SvtJxsErrorNoErrorEmptyQueue;
    auto result=state->pending.front();
    if (!blocking && result.wait_for(std::chrono::seconds(0))!=std::future_status::ready)
        return SvtJxsErrorNoErrorEmptyQueue;
    const auto completed=result.get();state->pending.pop_front();
    *frame=completed.frame;return completed.status;
}
static inline void rust_deadline_close(svt_jpeg_xs_decoder_api_t* dec) {
    if (!dec || !dec->private_ptr) return;
    auto* state=static_cast<RustDeadlineDecoder*>(dec->private_ptr);
    if (state->previous.valid()) state->previous.wait();
    dec->private_ptr=state->session;delete state;rust_decoder_close(dec);
}
