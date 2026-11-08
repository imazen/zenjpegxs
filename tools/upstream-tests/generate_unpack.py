"""Reuse upstream sign, corruption, nibble and group-selection assertions."""
from pathlib import Path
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
    # This additional scalar contract preserves the existing Rust oracle.
    # It deliberately does not map the conflicting upstream vector-vs-vector
    # case; the measured discrepancy remains an unresolved ledger entry.
    'TEST(unpack_data_test,RustOutOfRangeScalar) { XS_RUST_CHECK('
    'unpack_test_gcli_out_of_range(unpack_data_c,rust_unpack)); }']
    for suite,name,bindings in [
        ("unpack_data_test","unpack_sign",{"unpack_sign":"rust_sign"}),
        ("unpack_common","load_nibbles_matches_one_nibble",{
            "unpack_one_nibble":"rust_one_nibble","unpack_load_nibbles":"xs_rust_planes"}),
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
    EXPECT_EQ(memcmp(scalar,rust,sizeof(rust)),0);
); }
''')
    (output/"RustUnpackExtra.inc").write_text("\n\n".join(text)+"\n")


if __name__=="__main__":generate(*map(Path,sys.argv[1:]))
