"""Reuse original group-count, significance and histogram assertions."""
from pathlib import Path
import sys
from generate import extract, notice
from generate_colour import clone


def generate(reference,output):
    source=(reference / "tests/UnitTests/TestGcStageProcess.cc").read_text(encoding="utf-8-sig")
    text=[notice(source),'#include "TestGcStageProcess.cc"','#include "rust-kernels.h"']
    helper=extract(source,r"^void test_gc_stage_scalar\(")
    # The original helper is x86-only because of its reference dispatch choice.
    # On other targets use the same original scalar C reference, leaving all
    # vectors, candidate calls and assertions identical.
    helper=helper.replace("gc_precinct_stage_scalar_loop_ASM","gc_precinct_stage_scalar_loop_c")
    text += ['#ifndef ARCH_X86_64',helper,'#endif',
             'TEST(GcStage,RustGcli) { XS_RUST_CHECK(test_gc_stage_scalar(xs_rust_gcli)); }',
             'TEST(GcStage,RustSignificance) { XS_RUST_CHECK(test_gc_precinct_sigflags_max(xs_rust_significance)); }']
    text.append(clone(source,"GcStage","gc_stage_scalar_loop_neon","RustGcliGroups",
        {"gc_precinct_stage_scalar_loop_neon":"xs_rust_gcli_groups"}))
    # Additional control: every 16-bit value in every coefficient position,
    # plus every short/vector-tail width. The scalar C function is the oracle.
    text.append('''
#include <vector>
TEST(GcStage,RustGcliExhaustive) {
    XS_RUST_CHECK(
        svt_log2_32 = log2_32_c;
        std::vector<uint16_t> coeff(65536u * 4u);
        std::vector<uint8_t> expected(65536u + 7u, 0xa5);
        std::vector<uint8_t> actual(expected);
        for (unsigned lane = 0; lane < 4; ++lane) {
            std::fill(coeff.begin(), coeff.end(), uint16_t(0x8000));
            for (unsigned value = 0; value < 65536u; ++value)
                coeff[value * 4u + lane] = uint16_t(value);
            gc_precinct_stage_scalar_c(expected.data(),coeff.data(),4,uint32_t(coeff.size()));
            xs_rust_gcli(actual.data(),coeff.data(),4,uint32_t(coeff.size()));
            ASSERT_EQ(actual,expected) << "coefficient lane " << lane;
        }
        for (unsigned width = 0; width <= 257; ++width) {
            for (unsigned i = 0; i < width; ++i)
                coeff[i] = uint16_t(i * 40503u + width * 7919u);
            std::fill(expected.begin(),expected.end(),uint8_t(0xa5));
            std::fill(actual.begin(),actual.end(),uint8_t(0xa5));
            gc_precinct_stage_scalar_c(expected.data(),coeff.data(),4,width);
            xs_rust_gcli(actual.data(),coeff.data(),4,width);
            ASSERT_EQ(actual,expected) << "coefficient width " << width;
        }
    );
}
''')
    (output / "RustCounts.cc").write_text("\n\n".join(text)+"\n")


if __name__ == "__main__":
    generate(*map(Path,sys.argv[1:]))
