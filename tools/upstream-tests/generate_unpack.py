"""Reuse upstream sign, corruption, nibble and group-selection assertions."""
from pathlib import Path
import re
import sys
from generate import notice, extract
from generate_colour import clone


def generate(reference,output):
    source=(reference/"tests/UnitTests/TestUnPack.cc").read_text(encoding="utf-8-sig")
    text=[notice(source), '''
static int32_t rust_sign(bitstream_reader_t* r,uint16_t* dst,uint32_t n,uint32_t group,
    uint8_t leftover,int32_t* left) {
    EXPECT_EQ(group,4u);
    return xs_rust_sign(r->mem,r->size,&r->offset,&r->bits_used,dst,n,leftover,left);
}
static uint32_t rust_one_nibble(const uint8_t* mem,uint32_t nib) {
    return xs_rust_planes(mem,nib,1);
}
#ifndef ARCH_X86_64
''',extract(source,r"^static uint32_t one_nibble_ref\("),'#endif',
    # The reviewed corrupt-input contract is scalar-C parity. Keep the full
    # original corruption grid and a separate vector-C discrepancy witness.
    'TEST(unpack_data_test,RustOutOfRangeScalar) { XS_RUST_CHECK('
    'unpack_test_gcli_out_of_range(unpack_data_c,rust_unpack)); }']
    for suite,name,bindings in [
        ("unpack_data_test","unpack_sign",{"unpack_sign":"rust_sign"}),
        ("unpack_common","load_nibbles_matches_one_nibble",{
            "unpack_one_nibble":"rust_one_nibble","unpack_load_nibbles":"xs_rust_planes"}),
        ("unpack_common","safe_byte_count",{"unpack_safe_byte_count":"xs_rust_safe_starts"}),
        ("bit_scan","svt_first_set_bit",{"svt_first_set_bit":"xs_rust_first_group"}),
        ("bit_scan","vlc_leading_run",{"vlc_leading_run":"xs_rust_leading_run"}),
        ("unpack_data_common","budget_precheck_does_not_wrap",{"unpack_data_avx2":"rust_unpack"}),
        ("unpack_data_c","single_group_plane_read_is_bounded",{"unpack_data_c":"rust_unpack"}),
    ]:
        text.append(clone(source,suite,name,"Rust_"+name,bindings))
    text.append('''
TEST(unpack_data_test,RustCorruptLaneControl) { XS_RUST_CHECK(
    uint8_t bytes[128];memset(bytes,0xff,sizeof(bytes));uint8_t gcli=20;
    uint16_t scalar[4]{},vector[4]{},rust[4]{};uint8_t leftover=0;
    bitstream_reader_t reader;int32_t budget=2000;
    bitstream_reader_init(&reader,bytes,sizeof(bytes));
    ASSERT_EQ(unpack_data_c(&reader,scalar,4,&gcli,4,2,1,&leftover,&budget),SvtJxsErrorNone);
    bitstream_reader_init(&reader,bytes,sizeof(bytes));budget=2000;
#ifdef ARCH_X86_64
    ASSERT_EQ(unpack_data_avx2(&reader,vector,4,&gcli,4,2,1,&leftover,&budget),SvtJxsErrorNone);
#else
    ASSERT_EQ(unpack_data_neon(&reader,vector,4,&gcli,4,2,1,&leftover,&budget),SvtJxsErrorNone);
#endif
    bitstream_reader_init(&reader,bytes,sizeof(bytes));budget=2000;
    ASSERT_EQ(rust_unpack(&reader,rust,4,&gcli,4,2,1,&leftover,&budget),SvtJxsErrorNone);
    std::string s,v,r;
    for (unsigned i=0;i<4;i++) {s+=std::to_string(scalar[i])+",";v+=std::to_string(vector[i])+",";
        r+=std::to_string(rust[i])+",";}
    ::testing::Test::RecordProperty("scalar_c",s);
    ::testing::Test::RecordProperty("vector_c",v);
    ::testing::Test::RecordProperty("rust",r);
    ::testing::Test::RecordProperty("corruption_contract","scalar-c");
    EXPECT_EQ(s,"65532,65532,65532,65532,");
    EXPECT_EQ(v,"65532,65533,65533,65533,");
    EXPECT_EQ(memcmp(scalar,rust,sizeof(rust)),0);
); }
''')
    text.append('''
struct RustShortReader {uint8_t* mem;uint8_t bits_used;};
static void scalar_group_contract(uint8_t* gcli,uint8_t gtli,RustShortReader* short_reader,
    uint16_t* dst,uint32_t groups,uint32_t,bool nosign,bool rust) {
    bitstream_reader_t reader;bitstream_reader_init(&reader,short_reader->mem,1024);
    reader.bits_used=short_reader->bits_used;
    int32_t budget=1<<30;uint8_t leftover=0;
    const auto fn=rust ? rust_unpack:unpack_data_c;
    ASSERT_EQ(fn(&reader,dst,groups*4,gcli,4,gtli,nosign,&leftover,&budget),SvtJxsErrorNone);
    short_reader->mem+=reader.offset;short_reader->bits_used=reader.bits_used;
}
static void scalar_groups(uint8_t* g,uint8_t t,RustShortReader* r,uint16_t* d,uint32_t n,uint32_t s) {
    scalar_group_contract(g,t,r,d,n,s,false,false);
}
static void scalar_groups_nosign(uint8_t* g,uint8_t t,RustShortReader* r,uint16_t* d,uint32_t n,uint32_t s) {
    scalar_group_contract(g,t,r,d,n,s,true,false);
}
static void rust_groups(uint8_t* g,uint8_t t,RustShortReader* r,uint16_t* d,uint32_t n,uint32_t s) {
    scalar_group_contract(g,t,r,d,n,s,false,true);
}
static void rust_groups_nosign(uint8_t* g,uint8_t t,RustShortReader* r,uint16_t* d,uint32_t n,uint32_t s) {
    scalar_group_contract(g,t,r,d,n,s,true,true);
}
''')
    body=clone(source,"unpack_n_groups","AVX512_matches_AVX2","RustScalarContract",{
        "reader_short_t":"RustShortReader","unpack_n_groups":"scalar_groups",
        "unpack_n_groups_nosign":"scalar_groups_nosign","unpack_n_groups_avx512":"rust_groups",
        "unpack_n_groups_nosign_avx512":"rust_groups_nosign"})
    guard=r"\s*const CPU_FLAGS required = [^;]+;\s*if \(\(get_cpu_flags\(\) & required\) != required\)\s*{\s*GTEST_SKIP\(\);\s*}"
    body,count=re.subn(guard,"",body,count=1)
    if count!=1:raise ValueError("Original group parser ISA condition changed")
    text.append(body)
    (output/"RustUnpackExtra.inc").write_text("\n\n".join(text)+"\n")


if __name__=="__main__":generate(*map(Path,sys.argv[1:]))
