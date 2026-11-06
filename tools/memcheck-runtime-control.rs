// Diagnostic control for Memcheck reports from Rust's libtest runtime.
// This executable links no codec and makes no C calls; it is not a correctness gate.
#[test]
fn libtest_only() {}
