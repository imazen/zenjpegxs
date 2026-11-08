/* Test transport for collecting calls to a borrowed Rust writer. The actual
 * accumulator, bit cursor and byte writes live in the Rust codec. */
#pragma once
#include <vector>
#include "rust-kernels.h"
struct RustAccumulator {
    std::vector<uint64_t> values;
    std::vector<uint32_t> lengths;
    uint32_t kind=0;
};
static inline void rust_bitw_init(RustAccumulator* w,bitstream_writer_t*) {
    w->values.clear();w->lengths.clear();w->kind=0;
}
static inline void rust_nibw_init(RustAccumulator* w,bitstream_writer_t* target) {
    rust_bitw_init(w,target);w->kind=1;
}
static inline void rust_bitw_put(RustAccumulator* w,uint32_t value,uint32_t len) {
    w->values.push_back(value);w->lengths.push_back(len);
}
static inline void rust_nibw_put(RustAccumulator* w,uint32_t value) {
    rust_bitw_put(w,value,1);
}
static inline void rust_nibw_chunk(RustAccumulator* w,uint64_t value,uint32_t count) {
    w->values.push_back(value);w->lengths.push_back(count);
}
static inline void rust_vlc_put(RustAccumulator* w,uint8_t count) {
    w->kind=4;w->values.push_back(count);w->lengths.push_back(0);
}
static inline void rust_writer_finish(RustAccumulator* w,bitstream_writer_t* target) {
    xs_rust_accumulate(target->mem,target->size,&target->offset,&target->bits_used,
        w->values.data(),w->lengths.data(),w->values.size(),w->kind);
}
