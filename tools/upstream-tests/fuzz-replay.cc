/* Replay unchanged upstream C fuzz entry points against private Rust sessions.
 * This is bounded replay evidence, not a coverage-guided fuzzing duration. */
#include <cstdio>
#include <cstring>
#include <fstream>
#include <iterator>
#include <vector>
#include "rust-kernels.h"
#if !XS_FUZZ_ENCODER
#include "SampleFramesData.h"
#endif

extern "C" int LLVMFuzzerTestOneInput(const uint8_t*,size_t);
#if XS_FUZZ_ENCODER
extern "C" int xs_fuzz_self_test();
#endif

int main(int argc,char** argv) {
    if (argc<2) return 2;
    for (int i=1;i<argc;i++) {
        if (std::strcmp(argv[i],"--self-test")==0) {
#if XS_FUZZ_ENCODER
            if (xs_fuzz_self_test()) return 3;
#else
            const auto* source=Frame_Sample_1_16x16_8bit_422_bitstream;
            const size_t size=Frame_Sample_1_16x16_8bit_422_bitstream_size;
            for (size_t n=0;n<=size;n++) LLVMFuzzerTestOneInput(source,n);
            std::vector<uint8_t> changed(source,source+size);
            for (size_t j=0;j<size;j++) {
                changed[j]^=0x55;
                LLVMFuzzerTestOneInput(changed.data(),changed.size());
                changed[j]^=0x55;
            }
#endif
            if (xs_rust_frame_calls(XS_FUZZ_ENCODER ? 0:1)==0) return 4;
        } else {
            std::ifstream stream(argv[i],std::ios::binary);
            if (!stream) return 5;
            std::vector<uint8_t> bytes{std::istreambuf_iterator<char>(stream),{}};
            if (stream.bad()) return 6;
            LLVMFuzzerTestOneInput(bytes.data(),bytes.size());
        }
    }
    return 0;
}
