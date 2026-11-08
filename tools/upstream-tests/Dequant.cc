#include "TestDequant.cc"
#include "rust-kernels.h"
TEST_P(DequantFixture, RustUniform) { XS_RUST_CHECK(run_test_uniform(xs_rust_dequant)); }
TEST_P(DequantFixture, RustDeadzone) { XS_RUST_CHECK(run_test_deadzone(xs_rust_dequant)); }
