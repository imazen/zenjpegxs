#include "TestDwtLine.cc"
#include "rust-kernels.h"
TEST_F(DwtHorizontalLine, Rust) { XS_RUST_CHECK(run(xs_rust_dwt_h, "Rust")); }
