/* Unpublished framework interoperability transport. Numeric codec work uses
 * Rust; the pinned C SDK supplies ABI headers, defaults and allocation helpers.
 * This frame interface is for FFmpeg/GStreamer/MTL integration controls. */
#include <array>
#include <condition_variable>
#include <cstdlib>
#include <cstdio>
#include <mutex>
#include <new>
#include <thread>
#include "blocking-api-frame.h"

namespace {
using Result = RustBlockingSession::Result;
struct Bridge {
    std::mutex mutex;
    std::condition_variable changed;
    RustBlockingSession* codec=nullptr;
    svt_jpeg_xs_encoder_api_t* encoder=nullptr;
    svt_jpeg_xs_decoder_api_t* decoder=nullptr;
    svt_jpeg_xs_encoder_api_t enc{};
    svt_jpeg_xs_decoder_api_t dec{};
    std::array<svt_jpeg_xs_frame_t,2> jobs{};
    std::array<Result,2> results{};
    size_t job_head=0,job_count=0,result_head=0,result_count=0,inflight=0;
    bool stop=false,eoc=false,finished=false,space_notice=true;
    std::thread worker;
    void notice_space() {
        if (encoder && enc.callback_send_data_available)
            enc.callback_send_data_available(encoder,enc.callback_send_data_available_context);
        if (decoder && dec.callback_send_data_available)
            dec.callback_send_data_available(decoder,dec.callback_send_data_available_context);
    }
    void notice_result() {
        if (encoder && enc.callback_get_data_available)
            enc.callback_get_data_available(encoder,enc.callback_get_data_available_context);
        if (decoder && dec.callback_get_data_available)
            dec.callback_get_data_available(decoder,dec.callback_get_data_available_context);
    }
    void run() {
        for (;;) {
            svt_jpeg_xs_frame_t input{};
            bool have_job=false,space=false,end=false;
            {
                std::unique_lock<std::mutex> lock(mutex);
                changed.wait(lock,[&] {return stop || job_count || space_notice || eoc;});
                if (stop) return;
                space=space_notice;space_notice=false;
                if (job_count) {
                    input=jobs[job_head];job_head=(job_head+1)%2;--job_count;have_job=true;
                } else if (eoc) {finished=true;end=true;}
            }
            if (space) notice_space();
            if (end) {changed.notify_all();notice_result();return;}
            if (!have_job) continue;
            Result output{input,SvtJxsErrorUndefined};
            try {
                const auto status=encoder ? rust_encoder_send(&enc,&input,1):rust_decoder_send(&dec,&input,1);
                if (!codec->ready.empty()) {
                    output=codec->ready.front();codec->ready.pop_front();
                } else {
                    output.status=status ? status:SvtJxsErrorUndefined;
                    output.frame.bitstream.used_size=0;
                    output.frame.bitstream.ready_to_release=1;
                    output.frame.image.ready_to_release=1;
                }
            } catch (const std::bad_alloc&) {output.status=SvtJxsErrorInsufficientResources;}
            {
                std::lock_guard<std::mutex> lock(mutex);
                results[(result_head+result_count)%2]=output;++result_count;
            }
            changed.notify_all();notice_result();
        }
    }
    void start() {worker=std::thread([this] {run();});}
    ~Bridge() {
        {std::lock_guard<std::mutex> lock(mutex);stop=true;}
        changed.notify_all();
        if (worker.joinable()) worker.join();
        if (encoder) rust_encoder_close(&enc);
        else if (decoder) rust_decoder_close(&dec);
    }
    SvtJxsErrorType_t send(const svt_jpeg_xs_frame_t* input,uint8_t blocking) {
        if (!input) return SvtJxsErrorBadParameter;
        std::unique_lock<std::mutex> lock(mutex);
        if (blocking) changed.wait(lock,[&] {return stop || eoc || inflight<2;});
        if (stop) return SvtJxsErrorNoErrorFifoShutdown;
        if (eoc) return SvtJxsErrorBadParameter;
        if (inflight==2) return SvtJxsErrorNoErrorEmptyQueue;
        jobs[(job_head+job_count)%2]=*input;++job_count;++inflight;
        lock.unlock();changed.notify_all();return SvtJxsErrorNone;
    }
    SvtJxsErrorType_t get(svt_jpeg_xs_frame_t* output,uint8_t blocking) {
        if (!output) return SvtJxsErrorBadParameter;
        std::unique_lock<std::mutex> lock(mutex);
        if (blocking) changed.wait(lock,[&] {return stop || finished || result_count;});
        if (result_count) {
            const auto result=results[result_head];result_head=(result_head+1)%2;--result_count;--inflight;
            *output=result.frame;space_notice=true;
            lock.unlock();changed.notify_all();return result.status;
        }
        return finished ? SvtJxsDecoderEndOfCodestream:
            stop ? SvtJxsErrorNoErrorFifoShutdown:SvtJxsErrorNoErrorEmptyQueue;
    }
};
void receipt() {
    if (!xs_rust_frame_calls(0) && !xs_rust_frame_calls(1)) return;
    const auto* path=std::getenv("XS_RUST_RECEIPT");if (!path) return;
    auto* f=std::fopen(path,"wx");if (!f) std::abort();
    std::fprintf(f,"{\"backend\":\"rust-framework-frame-ffi\",\"encode_frames\":%llu,\"decode_frames\":%llu,\"packet_slices\":%llu}\n",
        (unsigned long long)xs_rust_frame_calls(0),(unsigned long long)xs_rust_frame_calls(1),
        (unsigned long long)xs_rust_packet_slices());
    if (std::fclose(f)) std::abort();
}
struct Register {Register() {std::atexit(receipt);}} registration;
}
extern "C" {
SvtJxsErrorType_t svt_jpeg_xs_encoder_init(uint64_t major,uint64_t minor,svt_jpeg_xs_encoder_api_t* encoder) {
    if (!encoder || encoder->slice_packetization_mode) return SvtJxsErrorBadParameter;
    auto status=rust_encoder_init(major,minor,encoder);if (status) return status;
    Bridge* state=nullptr;
    try {
        state=new Bridge;state->encoder=encoder;state->enc=*encoder;
        state->codec=static_cast<RustBlockingSession*>(encoder->private_ptr);
        encoder->private_ptr=state;state->start();return SvtJxsErrorNone;
    } catch (...) {
        if (state) delete state;else rust_encoder_close(encoder);
        encoder->private_ptr=nullptr;return SvtJxsErrorInsufficientResources;
    }
}
void svt_jpeg_xs_encoder_close(svt_jpeg_xs_encoder_api_t* encoder) {
    if (!encoder || !encoder->private_ptr) return;
    delete static_cast<Bridge*>(encoder->private_ptr);encoder->private_ptr=nullptr;
}
SvtJxsErrorType_t svt_jpeg_xs_encoder_send_picture(svt_jpeg_xs_encoder_api_t* encoder,svt_jpeg_xs_frame_t* frame,uint8_t blocking) {
    if (!encoder || !encoder->private_ptr) return SvtJxsErrorBadParameter;
    return static_cast<Bridge*>(encoder->private_ptr)->send(frame,blocking);
}
SvtJxsErrorType_t svt_jpeg_xs_encoder_get_packet(svt_jpeg_xs_encoder_api_t* encoder,svt_jpeg_xs_frame_t* frame,uint8_t blocking) {
    if (!encoder || !encoder->private_ptr) return SvtJxsErrorBadParameter;
    return static_cast<Bridge*>(encoder->private_ptr)->get(frame,blocking);
}
SvtJxsErrorType_t svt_jpeg_xs_decoder_init(uint64_t major,uint64_t minor,svt_jpeg_xs_decoder_api_t* decoder,
    const uint8_t* bytes,size_t size,svt_jpeg_xs_image_config_t* image) {
    if (!decoder || decoder->packetization_mode) return SvtJxsErrorBadParameter;
    const auto status=rust_decoder_init(major,minor,decoder,bytes,size,image);if (status) return status;
    Bridge* state=nullptr;
    try {
        state=new Bridge;state->decoder=decoder;state->dec=*decoder;
        state->codec=static_cast<RustBlockingSession*>(decoder->private_ptr);
        decoder->private_ptr=state;state->start();return SvtJxsErrorNone;
    } catch (...) {
        if (state) delete state;else rust_decoder_close(decoder);
        decoder->private_ptr=nullptr;return SvtJxsErrorInsufficientResources;
    }
}
void svt_jpeg_xs_decoder_close(svt_jpeg_xs_decoder_api_t* decoder) {
    if (!decoder || !decoder->private_ptr) return;
    delete static_cast<Bridge*>(decoder->private_ptr);decoder->private_ptr=nullptr;
}
SvtJxsErrorType_t svt_jpeg_xs_decoder_send_frame(svt_jpeg_xs_decoder_api_t* decoder,svt_jpeg_xs_frame_t* frame,uint8_t blocking) {
    if (!decoder || !decoder->private_ptr) return SvtJxsErrorDecoderInvalidPointer;
    return static_cast<Bridge*>(decoder->private_ptr)->send(frame,blocking);
}
SvtJxsErrorType_t svt_jpeg_xs_decoder_get_frame(svt_jpeg_xs_decoder_api_t* decoder,svt_jpeg_xs_frame_t* frame,uint8_t blocking) {
    if (!decoder || !decoder->private_ptr) return SvtJxsErrorDecoderInvalidPointer;
    return static_cast<Bridge*>(decoder->private_ptr)->get(frame,blocking);
}
SvtJxsErrorType_t svt_jpeg_xs_decoder_send_eoc(svt_jpeg_xs_decoder_api_t* decoder) {
    if (!decoder || !decoder->private_ptr) return SvtJxsErrorDecoderInvalidPointer;
    auto* state=static_cast<Bridge*>(decoder->private_ptr);
    {std::lock_guard<std::mutex> lock(state->mutex);state->eoc=true;}
    state->changed.notify_all();return SvtJxsErrorNone;
}
SvtJxsErrorType_t svt_jpeg_xs_decoder_send_packet(svt_jpeg_xs_decoder_api_t*,svt_jpeg_xs_frame_t*,uint32_t*) {
    return SvtJxsErrorUndefined;
}
SvtJxsErrorType_t svt_jpeg_xs_decoder_get_single_frame_size_with_proxy(const uint8_t* bytes,size_t size,
    svt_jpeg_xs_image_config_t* image,uint32_t* frame_size,uint32_t fast,proxy_mode_t proxy) {
    return rust_probe_proxy(bytes,size,image,frame_size,fast,proxy);
}
SvtJxsErrorType_t svt_jpeg_xs_decoder_get_single_frame_size(const uint8_t* bytes,size_t size,
    svt_jpeg_xs_image_config_t* image,uint32_t* frame_size,uint32_t fast) {
    return rust_probe(bytes,size,image,frame_size,fast);
}
}
