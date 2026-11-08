#include "TestDequant.cc"
#include "rust-kernels.h"
TEST_P(DequantFixture, RustUniform) { XS_RUST_CHECK(run_test_uniform(xs_rust_dequant)); }
TEST_P(DequantFixture, RustDeadzone) { XS_RUST_CHECK(run_test_deadzone(xs_rust_dequant)); }
// Retain the original disabled diagnostic's repetition counts. These adapter
// timings are not reported as codec benchmarks.
TEST_P(DequantFixture, RustRepeated) { XS_RUST_CHECK(
    run_test_speed(QUANT_TYPE_UNIFORM,xs_rust_dequant);
    run_test_speed(QUANT_TYPE_DEADZONE,xs_rust_dequant);
); }
