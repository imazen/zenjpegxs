"""Apply original writer and packing goldens to the real Rust writers."""
from pathlib import Path
import sys
from generate import extract,notice
from generate_colour import clone


def accumulators(reference,output):
    source=(reference/"tests/UnitTests/TestBitstreamReadWrite.cc").read_text(encoding="utf-8-sig")
    text=[notice(source),'#include "accumulators.h"']
    # Included from RustBitstream.cc, after its original fixture definitions.
    for name,nibble in [("bit_writer_matches_write_N_bits",False),
                        ("nibble_writer_matches_write_4_bits_align4",True)]:
        prefix="nibw" if nibble else "bitw"
        text.append(clone(source,"BitstreamWriteAccumulators",name,"Rust_"+name,{
            "nib_writer_t" if nibble else "bit_writer_t":"RustAccumulator",
            prefix+"_init":"rust_"+prefix+"_init",
            prefix+"_put":"rust_"+prefix+"_put",
            prefix+"_finish":"rust_writer_finish"}))
    name="nibble_writer_batches_match_single_nibbles"
    body=clone(source,"BitstreamWriteAccumulators",name,"Rust_"+name,{})
    for old,new in {
        "nib_writer_t w_cmp":"RustAccumulator w_cmp",
        "nibw_init(&w_cmp":"rust_nibw_init(&w_cmp",
        "nibw_put_chunk(&w_cmp":"rust_nibw_chunk(&w_cmp",
        "nibw_put_group(&w_cmp":"rust_nibw_chunk(&w_cmp",
        "nibw_finish(&w_cmp":"rust_writer_finish(&w_cmp",
    }.items():
        if old not in body:
            raise ValueError(f"Writer candidate changed upstream: {old}")
        body=body.replace(old,new)
    text.append(body)
    (output/"RustAccumulators.inc").write_text("\n\n".join(text)+"\n")


def pack(reference,output):
    source=(reference/"tests/UnitTests/TestPack.cc").read_text(encoding="utf-8-sig")
    text=[notice(source),'#include "TestPack.cc"','#include "accumulators.h"','''
static void rust_pack_groups(bitstream_writer_t* w,uint16_t* coeff,uint8_t* gcli,
    uint32_t groups,uint8_t gtli,uint8_t signs) {
    xs_rust_pack_groups(w->mem,w->size,&w->offset,&w->bits_used,coeff,gcli,groups,gtli,signs);
}
static void rust_pack_single(bitstream_writer_t* w,uint16_t* coeff,uint8_t gcli,uint8_t gtli) {
    xs_rust_pack_single(w->mem,w->size,&w->offset,&w->bits_used,coeff,gcli,gtli);
}
TEST(pack_data_groups,Rust) { XS_RUST_CHECK(pack_data_groups_test(rust_pack_groups)); }
''']
    text.append(clone(source,"pack_data_single_group","AVX2","Rust",
        {"pack_data_single_group_avx2":"rust_pack_single"}))
    text.append(clone(source,"pack_group_helper","data_single_group_sse_matches_c","RustSingle",
        {"pack_data_single_group_sse":"rust_pack_single"}))
    body=clone(source,"pack_group_helper","load_reversed_and_nibble","RustSignNibble",{})
    old="pack_group_nibble(reversed)"
    if old not in body:raise ValueError("Original sign-nibble assertion changed")
    # Keep the original C register-lane assertions as independent controls.
    # Rust has no reversed-register representation; its actual full group
    # writer supplies the same first (sign) nibble from the original samples.
    body=body.replace(old,"(xs_rust_pack_all_planes(buf) >> 60)",1)
    body=body.replace("XS_RUST_CHECK(",'''XS_RUST_CHECK(
        ::testing::Test::RecordProperty("c_only_assertion","C SIMD register lane reversal");
        ::testing::Test::RecordProperty("rust_numeric_assertion","first sign nibble from actual group writer");''',1)
    text.extend(['#ifdef ARCH_X86_64',body,'#endif'])
    text.append(clone(source,"vlc_put_unary","matches_vlc_encode_pack_bits","Rust",{
        "bit_writer_t":"RustAccumulator","bitw_init":"rust_bitw_init",
        "vlc_put_unary":"rust_vlc_put","bitw_finish":"rust_writer_finish"}))
    text.append('''
// Rust consumes the original coefficient view directly; the C SIMD register
// reversal is an implementation detail, not a Rust codec operation.
static inline const uint16_t* rust_coefficient_view(const uint16_t* data) {return data;}
struct RustPackGroups {bitstream_writer_t* target=nullptr;};
static inline void rust_groups_init(RustPackGroups* w,bitstream_writer_t* target) {w->target=target;}
static inline void rust_groups_finish(RustPackGroups*,bitstream_writer_t*) {}
static inline void rust_groups_masked(RustPackGroups* w,uint16_t* data,uint8_t* gcli,
    uint32_t groups,uint8_t gtli,int signs) {
    rust_pack_groups(w->target,data,gcli,groups,gtli,signs ? 0:1);
}
''')
    for name,bindings in [
        ("planes_word_matches_reference",{"pack_group_load_reversed":"rust_coefficient_view",
            "pack_group_planes_word":"xs_rust_pack_word"}),
        ("nonempty_mask_matches_reference",{"pack_nonempty_mask":"xs_rust_pack_nonempty"}),
        ("groups_masked_matches_reference",{"nib_writer_t":"RustPackGroups",
            "nibw_init":"rust_groups_init","nibw_finish":"rust_groups_finish",
            "pack_groups_masked":"rust_groups_masked"}),
        ("data_groups_sse_matches_reference",{"pack_data_groups_sse":"rust_pack_groups"}),
    ]:
        text.append(clone(source,"pack_group_helper",name,"Rust_"+name,bindings))
    text.append('TEST(rate_control_calc_vpred_cost_nosigf_,Rust) { XS_RUST_CHECK('
        'rate_control_calc_vpred_cost_nosigf_test(xs_rust_vpred_cost)); }')
    body=clone(source,"rate_control_calc_vpred_cost_sigf_nosigf_","AVX512","Rust",{
        "rate_control_calc_vpred_cost_sigf_nosigf_avx512":"xs_rust_vpred_both"})
    guard='''    if (!(CPU_FLAGS_AVX512F & get_cpu_flags())) {
        return;
    }'''
    if guard not in body:raise ValueError("Original vpred ISA condition changed")
    text.append(body.replace(guard,"",1))
    helpers=(reference/"tests/UnitTests/UnitTest_AVX512/TestPackUnpackHelpers_avx512.cc").read_text(encoding="utf-8-sig")
    for name in ["rand64","planes_to_lanes_ref","group_planes_ref"]:
        text.append(extract(helpers,r"^static uint64_t "+name+r"\("))
    for suite,name,bindings in [
        ("unpack_planes_to_lanes","avx512_matches_sse_and_reference",{
            "unpack_planes_to_lanes_sse":"xs_rust_unpack_planes",
            "unpack_planes_to_lanes":"xs_rust_unpack_planes"}),
        ("pack_group_planes_pdep","matches_reference",{"pack_group_planes_pdep":"xs_rust_pack_all_planes"}),
    ]:
        body=clone(helpers,suite,name,"Rust_"+name,bindings)
        guard='''    if (!avx512_usable()) {
        GTEST_SKIP();
    }'''
        if guard not in body:raise ValueError("Original helper ISA condition changed")
        text.append(body.replace(guard,"",1))
    text.append('''
#ifdef ARCH_X86_64
using OriginalPackGroups=nib_writer_t;
static inline void original_groups_init(OriginalPackGroups* w,bitstream_writer_t* target) {nibw_init(w,target);}
static inline void original_groups_finish(OriginalPackGroups* w,bitstream_writer_t* target) {nibw_finish(w,target);}
static inline void original_groups_pack(OriginalPackGroups* w,uint16_t* data,uint8_t* gcli,
    uint32_t groups,uint8_t gtli,int signs) {pack_groups_masked(w,data,gcli,groups,gtli,signs);}
#else
// Preserve the upstream x86 oracle there. On ARM the original scalar line
// packer has the same nibble-accumulator boundary and untouched-byte contract.
struct OriginalPackGroups {bitstream_writer_t* target=nullptr;};
static inline void original_groups_init(OriginalPackGroups* w,bitstream_writer_t* target) {w->target=target;}
static inline void original_groups_finish(OriginalPackGroups*,bitstream_writer_t*) {}
static inline void original_groups_pack(OriginalPackGroups* w,uint16_t* data,uint8_t* gcli,
    uint32_t groups,uint8_t gtli,int signs) {pack_data_groups_c(w->target,data,gcli,groups,gtli,signs ? 0:1);}
#endif
''')
    body=clone(helpers,"pack_groups_masked_pdep","matches_pack_groups_masked",
        "Rust_matches_pack_groups_masked",{"pack_groups_masked_pdep":"rust_groups_masked"})
    guard='''    if (!avx512_usable()) {
        GTEST_SKIP();
    }'''
    if guard not in body:raise ValueError("Original masked-packer ISA condition changed")
    body=body.replace(guard,"",1)
    for old,new in {
        "nib_writer_t nw_ref, nw_cmp;":"OriginalPackGroups nw_ref; RustPackGroups nw_cmp;",
        "nibw_init(&nw_ref":"original_groups_init(&nw_ref",
        "nibw_init(&nw_cmp":"rust_groups_init(&nw_cmp",
        "pack_groups_masked(&nw_ref":"original_groups_pack(&nw_ref",
        "nibw_finish(&nw_ref":"original_groups_finish(&nw_ref",
        "nibw_finish(&nw_cmp":"rust_groups_finish(&nw_cmp",
    }.items():
        if old not in body:raise ValueError(f"Original masked-packer binding changed: {old}")
        body=body.replace(old,new)
    text.append(body)
    (output/"RustPack.cc").write_text("\n\n".join(text)+"\n")


if __name__ == "__main__":
    reference,output=map(Path,sys.argv[1:])
    accumulators(reference,output)
    pack(reference,output)
