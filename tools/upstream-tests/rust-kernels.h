/* Test adapter, not a supported SVT-JPEG-XS ABI or a shipping library API.
 * All buffers must be aligned, initialized, valid for the stated element
 * count, and mutually disjoint, except image_shift's explicitly allowed alias.
 * Mutating exports require exclusive access. Zero-length arrays may be NULL.
 * Bad pointers are a caller error; a Rust assertion/panic fails the process.
 * No function retains pointers beyond its call. */
#pragma once
#include <stddef.h>
#include <stdint.h>
#include "Quant.h"
#include "BitstreamReader.h"
#ifdef __cplusplus
extern "C" {
#endif
uint64_t xs_rust_calls(void);
/* Counts actual encode_into/decode invocations, excluding probes and metadata. */
uint64_t xs_rust_frame_calls(uint32_t);
uint64_t xs_rust_packet_calls(void);
uint64_t xs_rust_packet_slices(void);
uint8_t xs_rust_encoder_packet(const void*,size_t,size_t*,size_t*);
/* xs_rust_unpack permits uninitialized writable destination elements. Other
 * in-place operations, including xs_rust_sign, require initialized elements. */
int32_t xs_rust_sign(const uint8_t*,uint32_t,uint32_t*,uint32_t*,uint16_t*,uint32_t,uint8_t,int32_t*);
uint64_t xs_rust_planes(const uint8_t*,uint32_t,uint32_t);
uint32_t xs_rust_first_group(uint64_t);
/* size<=100: count bounded word views in the real Rust reader. */
uint32_t xs_rust_safe_starts(uint32_t);
int8_t xs_rust_leading_run(uint32_t);
uint64_t xs_rust_pack_word(const uint16_t*,uint8_t,uint8_t);
uint64_t xs_rust_pack_nonempty(const uint8_t*,uint32_t,uint8_t);
uint64_t xs_rust_pack_all_planes(const uint16_t*);
uint64_t xs_rust_unpack_planes(uint64_t,uint8_t);
uint32_t xs_rust_vpred_cost(uint32_t,uint8_t*,uint8_t*,uint8_t*,uint8_t,uint8_t);
void xs_rust_vpred_both(uint32_t,uint32_t,uint8_t,uint32_t,uint8_t*,uint8_t*,uint8_t*,uint8_t*,uint8_t,uint8_t,uint32_t*,uint32_t*);
uint32_t xs_rust_each_tier(void (*)(void*), void*);
uint32_t xs_rust_with_dispatch(uint32_t,void (*)(void*),void*);
void xs_rust_quant(uint16_t*, uint32_t, uint8_t*, uint32_t, uint8_t, QUANT_TYPE);
void xs_rust_dequant(uint16_t*, uint32_t, uint8_t*, uint32_t, uint8_t, QUANT_TYPE);
void xs_rust_dwt_h(int32_t*, int32_t*, const int32_t*, uint32_t);
void xs_rust_idwt_h16(const int16_t*, const int16_t*, int32_t*, uint32_t, uint8_t);
void xs_rust_idwt_h32(const int32_t*, const int16_t*, int32_t*, uint32_t, uint8_t);
void xs_rust_hf0(uint32_t, int32_t*, const int32_t*, const int32_t*);
void xs_rust_lf0(uint32_t, int32_t*, const int32_t*, const int32_t*);
void xs_rust_lfhf0(uint32_t, int32_t*, int32_t*, const int32_t*, const int32_t*, const int32_t*);
void xs_rust_lfhfprev(uint32_t, int32_t*, int32_t*, const int32_t*, const int32_t*, const int32_t*, const int32_t*, const int32_t*);
void xs_rust_lfhfx(uint32_t, int32_t*, int32_t*, const int32_t*, const int32_t*, const int32_t*, const int32_t*);
void xs_rust_lfhflast(uint32_t, int32_t*, int32_t*, const int32_t*, const int32_t*, const int32_t*);
void xs_rust_recalc_hf(uint32_t, int32_t*, const int32_t*, const int32_t*, const int32_t*);
void xs_rust_idwt_v(const int32_t*, const int32_t*, const int32_t*, int32_t**, uint32_t, int32_t, int32_t, int32_t);
void xs_rust_idwt_recalc(const int32_t*, const int32_t*, const int32_t*, int32_t**, uint32_t, uint32_t);
void xs_rust_image_shift(uint16_t*, int32_t*, uint32_t, int32_t, int32_t);
void xs_rust_inv_sign(uint16_t*, uint32_t);
void xs_rust_scale8(const uint8_t*, int32_t*, uint32_t, uint8_t, int32_t);
void xs_rust_scale16(const uint16_t*, int32_t*, uint32_t, uint8_t, int32_t, uint8_t);
void xs_rust_scale16_msb(const uint16_t*, int32_t*, uint32_t, uint8_t, int32_t, uint8_t);
void xs_rust_scale_out16_msb(int32_t*, uint32_t, uint32_t, uint16_t*, uint32_t);
int32_t xs_rust_unpack(const uint8_t*, uint32_t, uint32_t*, uint32_t*, uint16_t*, uint32_t, const uint8_t*, uint8_t, uint8_t, uint8_t*, int32_t*);
/* Initialize from the first stream, decode it, then optionally decode a second
 * stream on the SAME decoder. NULL first/zero length => invalid-pointer status;
 * NULL second => one frame. Pixel buffers are allocated and released internally. */
int32_t xs_rust_decode_pair(const uint8_t*, size_t, const uint8_t*, size_t, uint32_t);
/* Opaque search ownership: new -> repeated next -> free, with no copying or
 * concurrent access. free(NULL) is allowed. next also writes an index on Found. */
void* xs_rust_search_new(uint32_t, uint32_t, uint8_t, uint32_t);
void xs_rust_search_free(void*);
int32_t xs_rust_search_next(void*, int32_t, uint32_t*);
uint8_t xs_rust_read4(const uint8_t*, uint32_t, uint32_t*, uint32_t*);
void xs_rust_update_bits(uint8_t*, uint32_t, uint32_t, uint32_t, uint8_t);
int32_t xs_rust_dwt_validate(uint32_t, uint32_t, uint32_t, uint32_t);
int32_t xs_rust_dwt_frame(const void*, uint32_t, uint32_t, uint32_t, uint8_t, uint32_t, uint32_t,
                          uint8_t, uint8_t, uint8_t, uint8_t, uint16_t*, size_t);
typedef struct {
    uint32_t width, height, horizontal, vertical, components, depth, sd, cpih;
    uint32_t bw, fq, tnlt, sigma, alpha, t1, t2, exponent, cf, e1, e2;
    uint32_t sx[4], sy[4], xcrg[4], ycrg[4];
} XsRustInverseConfig;
int32_t xs_rust_nlt_rows(const XsRustInverseConfig*,const int32_t*,uint32_t,void*,uint32_t,size_t,uint8_t);
void xs_rust_forward_rct(int32_t*,int32_t*,int32_t*,uint32_t);
void xs_rust_inverse_rct(int32_t*,int32_t*,int32_t*,uint32_t);
void xs_rust_gcli(uint8_t*,uint16_t*,uint32_t,uint32_t);
void xs_rust_gcli_groups(uint32_t,const uint16_t*,uint8_t*);
void xs_rust_significance(uint8_t*,uint8_t*,uint32_t,uint32_t);
void xs_rust_histogram(const uint8_t*,uint32_t,uint16_t*);
void xs_rust_pack_groups(uint8_t*,uint32_t,uint32_t*,uint32_t*,const uint16_t*,const uint8_t*,uint32_t,uint8_t,uint8_t);
void xs_rust_pack_single(uint8_t*,uint32_t,uint32_t*,uint32_t*,const uint16_t*,uint8_t,uint8_t);
void xs_rust_accumulate(uint8_t*,uint32_t,uint32_t*,uint32_t*,const uint64_t*,const uint32_t*,uint32_t,uint32_t);
/* params: encoder,nc,coefficient-group,significance-group,width,height,H,V,Sd,Cw,slice-height.
 * Live immutable handles support shared ownership only on the C++ side. Proxy
 * returns an independent clone; all owned handles must eventually be freed. */
void* xs_rust_pi_new(const uint32_t*,const uint32_t*,const uint32_t*,int32_t*);
void* xs_rust_pi_proxy(const void*,uint32_t,int32_t*);
void xs_rust_pi_free(void*);
void xs_rust_pi_visit(const void*,void (*)(void*,uint32_t,uint32_t,uint32_t,const uint32_t*),void*);
/* Blocking codec sessions. Encoder params use the existing 25-word oracle
 * config order; layout contains width,height,depth,plane-count,format followed
 * by four width/height pairs. Encoder data is borrowed until next encode/free. */
void* xs_rust_encoder_new(const uint32_t*,int32_t*,uint32_t*);
int32_t xs_rust_encoder_encode(void*,const void* const*,const uint32_t*,const uint32_t*);
const uint8_t* xs_rust_encoder_data(const void*,size_t*);
void xs_rust_encoder_free(void*);
void* xs_rust_decoder_new(const uint8_t*,size_t,uint32_t,uint32_t,uint32_t,int32_t*,uint32_t*);
void* xs_rust_decoder_new_mode(const uint8_t*,size_t,uint32_t,uint32_t,uint32_t,uint32_t,int32_t*,uint32_t*);
int32_t xs_rust_decoder_decode(void*,const uint8_t*,size_t,void* const*,const uint32_t*,const uint32_t*);
int32_t xs_rust_decoder_check_output(const void*,void* const*,const uint32_t*,const uint32_t*);
int32_t xs_rust_decoder_push(void*,const uint8_t*,size_t,uint32_t*,uint8_t*);
int32_t xs_rust_decoder_finish_packet(void*,void* const*,const uint32_t*,const uint32_t*);
void xs_rust_decoder_free(void*);
uint16_t xs_rust_profile(uint32_t,uint8_t,uint32_t,uint32_t);
uint16_t xs_rust_level(uint32_t,uint32_t,uint32_t,uint32_t,uint32_t);
uint32_t xs_rust_alignment_defaults(void);
void xs_rust_rgb8(const void*,void*,void*,void*,uint32_t);
void xs_rust_rgb16(const void*,void*,void*,void*,uint32_t);
uint32_t xs_rust_format(uint32_t,const uint32_t*,const uint32_t*);
uint32_t xs_rust_rgb_format(uint32_t,uint8_t);
int32_t xs_rust_probe(const uint8_t*,size_t,uint32_t,uint32_t,uint32_t*,uint32_t*);
uint8_t xs_rust_vlc_bits(int32_t,int32_t,int32_t);
void xs_rust_vlc_write(uint8_t*,uint32_t,uint32_t*,uint32_t*,uint8_t);
int32_t xs_rust_unary(const uint8_t*,uint32_t,uint32_t*,uint32_t*,uint32_t);
int32_t xs_rust_prediction_delta(int32_t,int32_t,int32_t);
int32_t xs_rust_gcli_decode(const uint8_t*,uint32_t,uint32_t*,uint32_t*,uint8_t*,uint32_t,uint32_t,
    const uint8_t*,uint8_t,const uint8_t*,uint8_t,uint32_t,uint32_t,uint8_t,uint8_t,int32_t*,uint8_t);
int32_t xs_rust_inverse_validate(const XsRustInverseConfig*);
int32_t xs_rust_inverse_frame(const XsRustInverseConfig*, const uint16_t* const*, const uint32_t*,
                              void* const*, const uint32_t*, const uint32_t*);
/* Legacy 2D records may have uninitialized padding/output storage. Only source
 * active pixels must be initialized; output padding is preserved. */
int32_t xs_rust_legacy_dwt_v(int32_t*, int32_t*, const int32_t*, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t);
int32_t xs_rust_legacy_dwt_h(int32_t*, int32_t*, const int32_t*, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t);
void xs_rust_legacy_idwt_v(const int32_t*, const int32_t*, int32_t*, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t);
void xs_rust_legacy_idwt_h(const int32_t*, const int32_t*, int32_t*, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t);
#ifdef __cplusplus
}

// Each added case proves that it reached Rust. C-only baseline cases do not
// contribute to the Rust coverage report. This is test instrumentation, not
// performance measurement; the adapter is unsuitable for benchmarking.
template <class Callback> static uint32_t xs_rust_permutations(Callback callback) {
    return xs_rust_each_tier([](void* context) { (*static_cast<Callback*>(context))(); }, &callback);
}
#define XS_RUST_CHECK(...) do { \
    const auto before = xs_rust_calls(); \
    ::testing::Test::RecordProperty("xs_backend", "rust"); \
    const auto permutations = xs_rust_permutations([&]() { __VA_ARGS__; }); \
    EXPECT_GT(xs_rust_calls(), before) << "fixture did not call Rust"; \
    EXPECT_GT(permutations, 0u); \
    ::testing::Test::RecordProperty("xs_rust_calls", std::to_string(xs_rust_calls() - before)); \
    ::testing::Test::RecordProperty("xs_dispatch_permutations", std::to_string(permutations)); \
} while (0)
#endif
