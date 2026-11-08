#include "TestQuant.cc"
#include "rust-kernels.h"
TEST_P(QuantTest, Rust) { XS_RUST_CHECK(run_correctness(xs_rust_quant)); }
