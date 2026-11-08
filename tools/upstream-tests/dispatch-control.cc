// Isolate dispatch harness TLS from codecs, C oracles, worker pools and GTest.
#include <cerrno>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
extern "C" uint32_t xs_rust_each_tier(void (*)(void*),void*);
static void visit(void* context) noexcept {++*static_cast<uint64_t*>(context);}
int main(int argc,char** argv) {
    if (argc!=2) return 2;
    char* end=nullptr;errno=0;
    const auto repetitions=std::strtoull(argv[1],&end,10);
    if (errno || !end || *end || !repetitions || *argv[1]=='-') return 2;
    uint64_t calls=0,permutations=0;
    for (uint64_t i=0;i<repetitions;i++) {
        const auto count=xs_rust_each_tier(visit,&calls);
        if (!count) return 1;
        permutations+=count;
    }
    std::printf("repetitions=%llu permutations=%llu callbacks=%llu\n",
        static_cast<unsigned long long>(repetitions),static_cast<unsigned long long>(permutations),
        static_cast<unsigned long long>(calls));
    return calls==permutations ? 0:1;
}
