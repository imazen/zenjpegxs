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
    text.append(clone(source,"vlc_put_unary","matches_vlc_encode_pack_bits","Rust",{
        "bit_writer_t":"RustAccumulator","bitw_init":"rust_bitw_init",
        "vlc_put_unary":"rust_vlc_put","bitw_finish":"rust_writer_finish"}))
    (output/"RustPack.cc").write_text("\n\n".join(text)+"\n")


if __name__ == "__main__":
    reference,output=map(Path,sys.argv[1:])
    accumulators(reference,output)
    pack(reference,output)
