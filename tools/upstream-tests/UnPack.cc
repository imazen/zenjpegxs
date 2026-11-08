#include "TestUnPack.cc"
#include "rust-kernels.h"
static SvtJxsErrorType_t rust_unpack(bitstream_reader_t* r, uint16_t* dst, uint32_t n, uint8_t* gcli,
                                    uint32_t group, uint8_t gtli, uint8_t signs, uint8_t* leftover, int32_t* budget) {
    EXPECT_EQ(group, 4u);
    return static_cast<SvtJxsErrorType_t>(xs_rust_unpack(r->mem, r->size, &r->offset, &r->bits_used,
                                                       dst, n, gcli, gtli, signs, leftover, budget));
}
TEST(unpack_data_test, Rust) { XS_RUST_CHECK(unpack_test(rust_unpack)); }
#include "RustUnpackExtra.inc"
