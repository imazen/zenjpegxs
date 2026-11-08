"""Build the original C fuzzer entry points around private Rust sessions."""
from pathlib import Path
import re
import sys
from generate import notice


def generate(reference, output):
    for kind in ["encoder", "decoder"]:
        source = (reference / "tests/FuzzyTests" / (kind + ".c")).read_text()
        # The private transport copies C descriptors, so initialize metadata
        # fields the original external C calls did not read.
        body = re.sub(r"\b(svt_jpeg_xs_(?:frame|bitstream_buffer|image_buffer)_t\s+\w+)\s*;",
                      r"\1 = {0};", source)
        prefix = notice(source) + "\n"
        if kind == "encoder":
            # The original config fuzzer deliberately leaves active source
            # pixels uninitialized. Such storage cannot be borrowed as Rust
            # integers. Initialize allocations in this fixture translation
            # unit only; preserve all original configuration bytes and limits.
            prefix += """
#include <stdlib.h>
static void* xs_initialized_fuzz_malloc(size_t n) {return calloc(1,n);}
#define malloc xs_initialized_fuzz_malloc
"""
            body += "\n#undef malloc\n"
            fields = re.findall(r"encoder->(\w+) = fuzzer->(\w+);", source)
            if len(fields) != 27:
                raise ValueError(f"Original encoder fuzzer fields changed: {fields}")
            body += """
int xs_fuzz_self_test(void) {
    svt_jpeg_xs_encoder_api_t encoder = {0};
    if (svt_jpeg_xs_encoder_load_default_parameters(SVT_JPEGXS_API_VER_MAJOR,
        SVT_JPEGXS_API_VER_MINOR,&encoder)) return 1;
    encoder.source_width=64;encoder.source_height=64;encoder.input_bit_depth=8;
    encoder.colour_format=COLOUR_FORMAT_PLANAR_YUV444;
    encoder.bpp_numerator=3;encoder.bpp_denominator=1;encoder.threads_num=4;
    config_short_t seed = {0};
"""
            body += "\n".join(f"    seed.{fuzzer}=encoder.{encoder};" for encoder, fuzzer in fields)
            body += """
    LLVMFuzzerTestOneInput((const uint8_t*)&seed,sizeof(seed));
    seed.lossless_enable=1;
    LLVMFuzzerTestOneInput((const uint8_t*)&seed,sizeof(seed));
    seed.lossless_enable=0;
    for (size_t i=0;i<sizeof(seed);i++) {
        config_short_t changed=seed;
        ((uint8_t*)&changed)[i]^=0x55;
        LLVMFuzzerTestOneInput((const uint8_t*)&changed,sizeof(changed));
    }
    return 0;
}
"""
        (output / ("RustFuzz" + kind.title() + ".c")).write_text(prefix + body)


if __name__ == "__main__":
    generate(*map(Path, sys.argv[1:]))
