#include "TestIdwtLine.cc"
#include "rust-kernels.h"
TEST_F(IdwtHorizontalLine, Rust16) {
    XS_RUST_CHECK(
        for (uint8_t shift = 0; shift <= 4; shift++) {
            for (uint32_t len = 2; len <= kMaxLen; len++) {
                fill_input(len, shift);
                reset_output();
                idwt_horizontal_line_lf16_hf16_c(in_lf16_, in_hf16_, out_ref_, len, shift);
                xs_rust_idwt_h16(in_lf16_, in_hf16_, out_mod_, len, shift);
                ASSERT_NO_FATAL_FAILURE(compare(len, "Rust16"));
            }
        }
    );
}
TEST_F(IdwtHorizontalLine, Rust32) {
    XS_RUST_CHECK(
        for (uint8_t shift = 0; shift <= 4; shift++) {
            for (uint32_t len = 2; len <= kMaxLen; len++) {
                fill_input(len, shift);
                reset_output();
                idwt_horizontal_line_lf32_hf16_c(in_lf32_, in_hf16_, out_ref_, len, shift);
                xs_rust_idwt_h32(in_lf32_, in_hf16_, out_mod_, len, shift);
                ASSERT_NO_FATAL_FAILURE(compare(len, "Rust32"));
            }
        }
    );
}
TEST_F(IdwtVerticalLine, Rust) { XS_RUST_CHECK(run(xs_rust_idwt_v, "Rust")); }
TEST_F(IdwtVerticalLine, RustRecalc) { XS_RUST_CHECK(run_recalc(xs_rust_idwt_recalc, "Rust")); }
