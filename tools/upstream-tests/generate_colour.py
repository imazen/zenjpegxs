"""Bind original NLT/RCT goldens without copying codec arithmetic."""
from pathlib import Path
import re
import sys

from generate import extract, notice, initialized_descriptors


def clone(source, suite, name, candidate, bindings, parameterized=False):
    macro = "TEST_P" if parameterized else "TEST"
    body = extract(source, rf"^{macro}\({re.escape(suite)},\s*{re.escape(name)}\)")
    body = re.sub(rf"^{macro}\([^)]*\)", f"{macro}({suite}, {candidate})", body, count=1)
    start = body.index("{")+1
    content = initialized_descriptors(body[start:-1])
    for old, new in bindings.items():
        content = re.sub(r"\b"+re.escape(old)+r"\b",new,content)
    return body[:start]+"\nXS_RUST_CHECK(\n"+content+"\n);\n}"


def nlt(reference, output):
    source = (reference / "tests/UnitTests/TestNlt.cc").read_text(encoding="utf-8-sig")
    text = [notice(source), '#include "rust-kernels.h"', '#include "Pi.h"',
            '#include "SvtJpegxsDec.h"', '#include "Precinct.h"', '''
static XsRustInverseConfig rust_nlt_config(uint32_t w,uint32_t h,uint32_t bw,uint32_t depth) {
    XsRustInverseConfig cfg{};
    cfg.width=w; cfg.height=h; cfg.bw=bw; cfg.depth=depth; cfg.components=1;
    cfg.sx[0]=1; cfg.sy[0]=1;
    return cfg;
}
static void rust_nlt_plane(const pi_t* pi,int32_t* comps[4],uint32_t bw,uint32_t depth,
    svt_jpeg_xs_image_buffer_t* out) {
    for (unsigned c=0;c<pi->comps_num;c++) {
        auto cfg=rust_nlt_config(pi->components[c].width,pi->components[c].height,bw,depth);
        const auto samples=(size_t)(cfg.height-1)*out->stride[c]+cfg.width;
        ASSERT_EQ(xs_rust_nlt_rows(&cfg,comps[c],cfg.width,out->data_yuv[c],out->stride[c],
            samples*(depth<=8 ? 1:2),0),0);
    }
}
static void rust_nlt_line(int32_t* src,uint32_t depth,picture_header_dynamic_t* hdr,
    uint16_t* out,uint32_t w,uint8_t msb) {
    auto cfg=rust_nlt_config(w,1,hdr->hdr_Bw,depth);
    cfg.tnlt=hdr->hdr_Tnlt;
    if (cfg.tnlt==1) {cfg.sigma=hdr->hdr_Tnlt_sigma;cfg.alpha=hdr->hdr_Tnlt_alpha;}
    if (cfg.tnlt==2) {cfg.t1=hdr->hdr_Tnlt_t1;cfg.t2=hdr->hdr_Tnlt_t2;cfg.exponent=hdr->hdr_Tnlt_e;}
    ASSERT_EQ(xs_rust_nlt_rows(&cfg,src,w,out,w,(size_t)w*2,msb),0);
}
''']
    # Nlt.cc already includes TestNlt.cc, preserving the original test definitions.
    for suite,name,bindings in [
        ("Nlt_Linear_Output_8bit","8AVX2",{"linear_output_scaling_8bit_avx2":"rust_nlt_plane"}),
        ("Nlt_Linear_Output_16bit","AVX2",{"linear_output_scaling_16bit_avx2":"rust_nlt_plane"}),
        ("Nlt_Inverse_Transform_Line_16bit_MSB","QuadraticAndExtended",
         {"nlt_inverse_transform_line_16bit":"rust_nlt_line"}),
    ]:
        if name == "QuadraticAndExtended":
            # Keep the independent original C LSB golden; only the MSB
            # candidate changes, preserving every original alignment assertion.
            body=clone(source,suite,name,"Rust",{})
            body=body.replace("nlt_inverse_transform_line_16bit(in, depth, &hdr, out_msb, w, 1)",
                              "rust_nlt_line(in, depth, &hdr, out_msb, w, 1)")
            if "rust_nlt_line(in" not in body:
                raise ValueError("NLT candidate binding changed upstream")
            text.append(body)
        else:
            text.append(clone(source,suite,name,"Rust",bindings))
    output.write_text("\n\n".join(text)+"\n")


def mct(reference,output):
    source=(reference / "tests/UnitTests/TestMctEnc.cc").read_text(encoding="utf-8-sig")
    name="ForwardRctIsExactInverseOfDecoderInverseRct"
    text=[notice(source),'#include "TestMctEnc.cc"','#include "rust-kernels.h"', '''
static void rust_inverse_rct(int32_t* comps[4],const pi_t* pi,
    picture_header_dynamic_t*,uint8_t cpih) {
    ASSERT_EQ(cpih,1);
    for (unsigned y=0;y<pi->height;y++) {
        const auto offset=(size_t)y*pi->width;
        xs_rust_inverse_rct(comps[0]+offset,comps[1]+offset,comps[2]+offset,pi->width);
    }
}
''']
    text.append(clone(source,"MctEnc",name,"RustForward",
        {"forward_rct_line":"xs_rust_forward_rct"},True))
    text.append(clone(source,"MctEnc",name,"RustInverse",
        {"mct_inverse_transform":"rust_inverse_rct"},True))
    output.write_text("\n\n".join(text)+"\n")


if __name__ == "__main__":
    root,output=map(Path,sys.argv[1:])
    nlt(root,output/"RustNltExtra.inc")
    mct(root,output/"RustMctEnc.cc")
