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
    (output / "RustCounts.cc").write_text("\n\n".join(text)+"\n")


if __name__ == "__main__":
    generate(*map(Path,sys.argv[1:]))
