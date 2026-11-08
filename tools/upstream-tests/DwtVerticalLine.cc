#include "TestDwtVerticalLine.cc"
#include "rust-kernels.h"
TEST_F(DwtVerticalLine, Rust) {
    XS_RUST_CHECK(run_hf_line_0(xs_rust_hf0, "Rust"));
    XS_RUST_CHECK(run_lf_line_0(xs_rust_lf0, "Rust"));
    XS_RUST_CHECK(run_lf_hf_line_0(xs_rust_lfhf0, "Rust"));
    XS_RUST_CHECK(run_lf_hf_line_x_prev(xs_rust_lfhfprev, "Rust"));
    XS_RUST_CHECK(run_lf_hf_hf_line_x(xs_rust_lfhfx, "Rust"));
    XS_RUST_CHECK(run_lf_hf_hf_last_even(xs_rust_lfhflast, "Rust"));
    XS_RUST_CHECK(run_recalc_hf_prev(xs_rust_recalc_hf, "Rust"));
}
