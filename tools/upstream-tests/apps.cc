/* Private link adapter for the unchanged upstream command-line applications.
 * C retains file/argument/pool handling; every frame uses the real Rust codec.
 * This transport is test infrastructure, not a shipped SVT-compatible API.
 * Packet input is reassembled in safe Rust before frame decoding. */
#include <condition_variable>
#include <cstdio>
#include <cstdlib>
#include <mutex>
#include <new>
#include "blocking-api.h"

struct AppSession {
    std::mutex mutex;
    std::condition_variable available;
    RustBlockingSession* codec=nullptr;
    bool eoc=false;
};
static const char* dispatch_name="native";

static void write_receipt() {
    const char* path=std::getenv("XS_RUST_RECEIPT");
    if (!path) return;
    auto* output=std::fopen(path,"wx");
    if (!output) std::abort();
    std::fprintf(output,"{\"xs_backend\":\"rust\",\"xs_rust_calls\":%llu,\"xs_encode_frames\":%llu,\"xs_decode_frames\":%llu,\"xs_packet_decode_frames\":%llu,\"xs_packet_slice_calls\":%llu,\"dispatch\":\"%s\",\"packet_input\":%s,\"packet_transport\":\"incremental-slice-reconstruction\"}\n",
        static_cast<unsigned long long>(xs_rust_calls()),static_cast<unsigned long long>(xs_rust_frame_calls(0)),
        static_cast<unsigned long long>(xs_rust_frame_calls(1)),static_cast<unsigned long long>(xs_rust_packet_calls()),
        static_cast<unsigned long long>(xs_rust_packet_slices()),dispatch_name,xs_rust_packet_calls() ? "true":"false");
    if (std::fclose(output)) std::abort();
}
struct ReceiptRegistration {ReceiptRegistration() {
    std::fputs("Upstream C application with private Rust codec bindings; adapter timings are not benchmarks.\n",stderr);
    std::atexit(write_receipt);
}};
static ReceiptRegistration receipt_registration;

extern "C" {
int __real_main(int,char**);
int __wrap_main(int argc,char** argv) {
    const char* requested=std::getenv("XS_RUST_DISPATCH");
    uint32_t mode=0;
    if (requested && std::strcmp(requested,"scalar")==0) {mode=1;dispatch_name="scalar";}
    else if (requested && std::strcmp(requested,"avx2-cap")==0) {mode=2;dispatch_name="avx2-cap";}
    else if (requested && std::strcmp(requested,"native")!=0) return 4;
    struct MainArguments {int argc;char** argv;int result;};
    MainArguments arguments{argc,argv,4};
    const auto count=xs_rust_with_dispatch(mode,[](void* context) {
        auto* args=static_cast<MainArguments*>(context);args->result=__real_main(args->argc,args->argv);
    },&arguments);
    if (count!=1) std::abort();
    return arguments.result;
}
SvtJxsErrorType_t __wrap_svt_jpeg_xs_encoder_init(uint64_t major,uint64_t minor,svt_jpeg_xs_encoder_api_t* enc) {
    try {
    auto status=rust_encoder_init(major,minor,enc);
    if (status) return status;
    try {
    auto* session=new AppSession;session->codec=static_cast<RustBlockingSession*>(enc->private_ptr);
    enc->private_ptr=session;
    return SvtJxsErrorNone;
    } catch (const std::bad_alloc&) {rust_encoder_close(enc);throw;}
    } catch (const std::bad_alloc&) {return SvtJxsErrorInsufficientResources;}
}
void __wrap_svt_jpeg_xs_encoder_close(svt_jpeg_xs_encoder_api_t* enc) {
    if (!enc || !enc->private_ptr) return;
    auto* session=static_cast<AppSession*>(enc->private_ptr);
    enc->private_ptr=session->codec;rust_encoder_close(enc);delete session;
}
SvtJxsErrorType_t __wrap_svt_jpeg_xs_encoder_send_picture(svt_jpeg_xs_encoder_api_t* enc,
    svt_jpeg_xs_frame_t* frame,uint8_t blocking) {
    if (!enc || !enc->private_ptr || !frame) return SvtJxsErrorBadParameter;
    auto* session=static_cast<AppSession*>(enc->private_ptr);
    std::lock_guard<std::mutex> lock(session->mutex);
    auto codec=*enc;codec.private_ptr=session->codec;
    // The real Rust session retains the requested packetization configuration.
    // The blocking helper copies the complete frame, then the actual Rust
    // packet ranges determine the C application's queued output views.
    codec.slice_packetization_mode=0;
    const auto status=rust_encoder_send(&codec,frame,blocking);
    if (status && status!=SvtJxsErrorBadParameter) {
        auto error=*frame;error.bitstream.used_size=0;error.bitstream.last_packet_in_frame=1;
        error.bitstream.ready_to_release=1;error.image.ready_to_release=1;
        session->codec->ready.push_back({error,status});
    } else if (!status && enc->slice_packetization_mode) {
        auto result=session->codec->ready.back();session->codec->ready.pop_back();
        size_t start=0,end=0,index=0;
        while (xs_rust_encoder_packet(session->codec->codec,index++,&start,&end)) {
            if (end>result.frame.bitstream.used_size || start>=end) std::abort();
            auto packet=result;const bool last=end==result.frame.bitstream.used_size;
            packet.frame.bitstream.buffer+=start;packet.frame.bitstream.used_size=end-start;
            packet.frame.bitstream.allocation_size-=start;
            packet.frame.bitstream.last_packet_in_frame=last;
            packet.frame.bitstream.ready_to_release=last;packet.frame.image.ready_to_release=last;
            session->codec->ready.push_back(packet);
        }
        if (index<=1) std::abort();
    }
    session->available.notify_one();return status==SvtJxsErrorBadParameter ? status:SvtJxsErrorNone;
}
SvtJxsErrorType_t __wrap_svt_jpeg_xs_encoder_get_packet(svt_jpeg_xs_encoder_api_t* enc,
    svt_jpeg_xs_frame_t* frame,uint8_t blocking) {
    if (!enc || !enc->private_ptr || !frame) return SvtJxsErrorBadParameter;
    auto* session=static_cast<AppSession*>(enc->private_ptr);
    std::unique_lock<std::mutex> lock(session->mutex);
    if (blocking) session->available.wait(lock,[&] {return !session->codec->ready.empty();});
    auto codec=*enc;codec.private_ptr=session->codec;
    return rust_encoder_get(&codec,frame,1);
}
SvtJxsErrorType_t __wrap_svt_jpeg_xs_decoder_init(uint64_t major,uint64_t minor,svt_jpeg_xs_decoder_api_t* dec,
    const uint8_t* bytes,size_t size,svt_jpeg_xs_image_config_t* image) {
    try {
    auto status=rust_decoder_init(major,minor,dec,bytes,size,image);
    if (status) return status;
    try {
    auto* session=new AppSession;session->codec=static_cast<RustBlockingSession*>(dec->private_ptr);
    dec->private_ptr=session;return SvtJxsErrorNone;
    } catch (const std::bad_alloc&) {rust_decoder_close(dec);throw;}
    } catch (const std::bad_alloc&) {return SvtJxsErrorInsufficientResources;}
}
void __wrap_svt_jpeg_xs_decoder_close(svt_jpeg_xs_decoder_api_t* dec) {
    if (!dec || !dec->private_ptr) return;
    auto* session=static_cast<AppSession*>(dec->private_ptr);
    dec->private_ptr=session->codec;rust_decoder_close(dec);delete session;
}
SvtJxsErrorType_t __wrap_svt_jpeg_xs_decoder_send_frame(svt_jpeg_xs_decoder_api_t* dec,
    svt_jpeg_xs_frame_t* frame,uint8_t blocking) {
    if (!dec || !dec->private_ptr || !frame) return SvtJxsErrorDecoderInvalidPointer;
    auto* session=static_cast<AppSession*>(dec->private_ptr);
    std::lock_guard<std::mutex> lock(session->mutex);
    auto codec=*dec;codec.private_ptr=session->codec;
    const auto status=rust_decoder_send(&codec,frame,blocking);
    session->available.notify_one();return status;
}
SvtJxsErrorType_t __wrap_svt_jpeg_xs_decoder_get_frame(svt_jpeg_xs_decoder_api_t* dec,
    svt_jpeg_xs_frame_t* frame,uint8_t blocking) {
    if (!dec || !dec->private_ptr || !frame) return SvtJxsErrorDecoderInvalidPointer;
    auto* session=static_cast<AppSession*>(dec->private_ptr);
    std::unique_lock<std::mutex> lock(session->mutex);
    if (blocking) session->available.wait(lock,[&] {return session->eoc || !session->codec->ready.empty();});
    if (session->codec->ready.empty() && session->eoc) return SvtJxsDecoderEndOfCodestream;
    auto codec=*dec;codec.private_ptr=session->codec;
    return rust_decoder_get(&codec,frame,1);
}
SvtJxsErrorType_t __wrap_svt_jpeg_xs_decoder_send_packet(svt_jpeg_xs_decoder_api_t* dec,
    svt_jpeg_xs_frame_t* frame,uint32_t* consumed) {
    if (!dec || !dec->private_ptr) return SvtJxsErrorDecoderInvalidPointer;
    auto* session=static_cast<AppSession*>(dec->private_ptr);
    std::lock_guard<std::mutex> lock(session->mutex);
    auto codec=*dec;codec.private_ptr=session->codec;
    const auto status=rust_decoder_packet(&codec,frame,consumed);
    session->available.notify_one();return status;
}
SvtJxsErrorType_t __wrap_svt_jpeg_xs_decoder_send_eoc(svt_jpeg_xs_decoder_api_t* dec) {
    if (!dec || !dec->private_ptr) return SvtJxsErrorDecoderInvalidPointer;
    auto* session=static_cast<AppSession*>(dec->private_ptr);
    std::lock_guard<std::mutex> lock(session->mutex);
    auto codec=*dec;codec.private_ptr=session->codec;
    const auto status=rust_decoder_eoc(&codec);
    session->eoc=true;session->available.notify_one();return status;
}
SvtJxsErrorType_t __wrap_svt_jpeg_xs_decoder_get_single_frame_size_with_proxy(const uint8_t* bytes,size_t size,
    svt_jpeg_xs_image_config_t* image,uint32_t* frame_size,uint32_t fast,proxy_mode_t proxy) {
    return rust_probe_proxy(bytes,size,image,frame_size,fast,proxy);
}
SvtJxsErrorType_t __wrap_svt_jpeg_xs_decoder_get_single_frame_size(const uint8_t* bytes,size_t size,
    svt_jpeg_xs_image_config_t* image,uint32_t* frame_size,uint32_t fast) {
    return rust_probe(bytes,size,image,frame_size,fast);
}
}
