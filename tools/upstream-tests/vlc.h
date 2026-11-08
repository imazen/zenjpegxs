/* Private adapters: all VLC arithmetic and bounded reads call the actual Rust
 * codec. C band metadata is translated without reading inactive fields. */
#pragma once
#include "rust-kernels.h"
static thread_local bool rust_previous_rows_initialized=true;
struct RustPreviousRows {
    bool previous;
    explicit RustPreviousRows(bool initialized):previous(rust_previous_rows_initialized) {
        rust_previous_rows_initialized=initialized;
    }
    ~RustPreviousRows() {rust_previous_rows_initialized=previous;}
};
static inline void rust_vlc_pack(bitstream_writer_t* w,uint8_t count) {
    xs_rust_vlc_write(w->mem,w->size,&w->offset,&w->bits_used,count);
}
static inline void rust_vlc_encode(bitstream_writer_t* w,int delta,int prediction,int gtli) {
    rust_vlc_pack(w,xs_rust_vlc_bits(delta,prediction,gtli));
}
static inline void rust_vlc_simple(bitstream_writer_t* w,int delta) {rust_vlc_encode(w,delta,0,0);}
static inline int rust_vlc_decode(bitstream_reader_t* r,int prediction,int gtli) {
    const auto code=xs_rust_unary(r->mem,r->size,&r->offset,&r->bits_used,32);
    return code<0 ? -1:xs_rust_prediction_delta(code,prediction,gtli);
}
static inline int rust_vlc_zero_decode(bitstream_reader_t* r) {
    return xs_rust_unary(r->mem,r->size,&r->offset,&r->bits_used,32);
}
static inline SvtJxsErrorType_t rust_gcli(bitstream_reader_t* r,precinct_band_t* data,
    precinct_band_t* top,precinct_band_info_t* info,int y,int max_lines,int mode,int run,int32_t* left) {
    const uint32_t sw=(mode&2) ? info->significance_width:0;
    const uint8_t* sig=(mode&2) ? data->significance_data:nullptr;
    const uint8_t* previous=((mode&1) && y==0) ? top->gcli_data:nullptr;
    const uint8_t top_gtli=((mode&1) && y==0) ? top->gtli:0;
    return static_cast<SvtJxsErrorType_t>(xs_rust_gcli_decode(r->mem,r->size,&r->offset,&r->bits_used,
        data->gcli_data,info->gcli_width,sw,sig,data->gtli,previous,top_gtli,
        y,max_lines,mode,run,left,rust_previous_rows_initialized));
}
static inline SvtJxsErrorType_t rust_gcli_zero(bitstream_reader_t* r,precinct_band_t* d,
    precinct_band_info_t* i,int y,int32_t* left) {return rust_gcli(r,d,nullptr,i,y,1,0,0,left);}
static inline SvtJxsErrorType_t rust_gcli_zero_sig(bitstream_reader_t* r,precinct_band_t* d,
    precinct_band_info_t* i,int y,int32_t* left) {return rust_gcli(r,d,nullptr,i,y,1,2,0,left);}
static inline SvtJxsErrorType_t rust_gcli_vertical(bitstream_reader_t* r,precinct_band_t* d,
    precinct_band_t* t,precinct_band_info_t* i,int y,int lines,int32_t* left) {
    return rust_gcli(r,d,t,i,y,lines,1,0,left);
}
static inline SvtJxsErrorType_t rust_gcli_vertical_sig(bitstream_reader_t* r,precinct_band_t* d,
    precinct_band_t* t,precinct_band_info_t* i,int y,int run,int lines,int32_t* left) {
    return rust_gcli(r,d,t,i,y,lines,3,run,left);
}
