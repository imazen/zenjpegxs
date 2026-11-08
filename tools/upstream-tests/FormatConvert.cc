#include "TestFormatConvert.cc"
#include "rust-kernels.h"
TEST(test_packed_to_planar_rgb_8bit,Rust) {
    XS_RUST_CHECK(test_packed_to_planar_rgb_8bit(xs_rust_rgb8));
}
TEST(test_packed_to_planar_rgb_16bit,Rust) {
    XS_RUST_CHECK(test_packed_to_planar_rgb_16bit(xs_rust_rgb16));
}
