#include "TestNlt.cc"
#include "rust-kernels.h"
TEST(image_shift, Rust) { XS_RUST_CHECK(test_image_shift(xs_rust_image_shift)); }
TEST(test_inverse_sign, Rust) { XS_RUST_CHECK(test_inv_sign(xs_rust_inv_sign)); }
TEST(Nlt_Linear_Input_8bit, Rust) { XS_RUST_CHECK(test_linear_input_scaling_line_8bit(xs_rust_scale8)); }
TEST(Nlt_Linear_Input_16bit, Rust) { XS_RUST_CHECK(test_linear_input_scaling_line_16bit(xs_rust_scale16)); }
TEST(Nlt_Linear_Input_16bit_MSB, Rust) { XS_RUST_CHECK(test_linear_input_scaling_line_16bit_msb(xs_rust_scale16_msb)); }
TEST(Nlt_Linear_Output_16bit_MSB, Rust) { XS_RUST_CHECK(test_linear_output_scaling_16bit_line_msb(xs_rust_scale_out16_msb)); }
#include "RustNltExtra.inc"
