"""Apply original topology/proxy golden tables to the actual Rust Pi."""
from pathlib import Path
import sys
from generate import notice
from generate_colour import clone


def generate(reference,output):
    source=(reference / "tests/UnitTests/TestPi.cc").read_text(encoding="utf-8-sig")
    text=[notice(source),'#include "TestPi.cc"','#include "rust-kernels.h"','#include <memory>', '''
struct RustPi : pi_t {
    std::shared_ptr<void> state;
    RustPi(): pi_t{} {}
};
// Copy actual Rust metadata into the C fixture's assertion view. No geometry
// or topology is calculated here. Fields absent from Rust (display coordinates,
// for example) are not claimed as covered and upstream source drift fails closed.
static void rust_pi_visit(void* context,uint32_t kind,uint32_t c,uint32_t b,const uint32_t* v) {
    auto& p=*static_cast<pi_t*>(context);
    if (kind==0) {
        p.comps_num=v[0];p.width=v[1];p.height=v[2];p.decom_h=v[3];p.decom_v=v[4];
        p.bands_num_all=v[5];p.bands_num_exists=v[6];p.coeff_group_size=v[7];
        p.significance_group_size=v[8];p.Sd=v[9];p.precincts_per_slice=v[10];
        p.precincts_col_num=v[11];p.precincts_line_num=v[12];p.slice_num=v[13];
        p.use_short_header=v[14];p.packets_num=v[15];
    } else if (kind==1) {
        auto& comp=p.components[c];
        comp.Sx=v[0];comp.Sy=v[1];comp.width=v[2];comp.height=v[3];
        comp.decom_h=v[4];comp.decom_v=v[5];comp.precinct_height=v[6];comp.bands_num=v[7];
    } else if (kind==2) {
        auto& band=p.components[c].bands[b];
        band.band_id=v[0];band.width=v[1];band.height=v[2];band.height_lines_num=v[3];
        band.gain=v[4];band.priority=v[5];
    } else if (kind==3) {
        p.global_band_info[c].comp_id=v[0];p.global_band_info[c].band_id=v[1];
    } else if (kind==4) {
        p.packets[c].band_start=v[0];p.packets[c].band_stop=v[1];p.packets[c].line_idx=v[2];
    }
}
static void rust_pi_assign(RustPi* p,void* state) {
    p->state=std::shared_ptr<void>(state,xs_rust_pi_free);
    xs_rust_pi_visit(state,rust_pi_visit,static_cast<pi_t*>(p));
}
static SvtJxsErrorType_t rust_pi_compute(RustPi* p,uint8_t encoder,uint32_t nc,uint32_t group,
    uint32_t sig,uint32_t w,uint32_t h,uint32_t H,uint32_t V,uint32_t sd,uint32_t* sx,uint32_t* sy,
    uint32_t cw,uint32_t slice_height) {
    uint32_t params[]={encoder,nc,group,sig,w,h,H,V,sd,cw,slice_height};
    // The C sampling factory initializes only active components. Normalize the
    // unused entries instead of reading uninitialized stack padding into Rust.
    uint32_t sampling_x[4]{},sampling_y[4]{};
    for (uint32_t c=0;c<nc && c<4;c++) {sampling_x[c]=sx[c];sampling_y[c]=sy[c];}
    int32_t status=0;
    auto state=xs_rust_pi_new(params,sampling_x,sampling_y,&status);
    if (state) rust_pi_assign(p,state);
    return static_cast<SvtJxsErrorType_t>(status);
}
static SvtJxsErrorType_t rust_pi_proxy(RustPi* p,proxy_mode_t mode,uint32_t) {
    int32_t status=0;
    auto state=xs_rust_pi_proxy(p->state.get(),mode,&status);
    if (state) rust_pi_assign(p,state);
    return static_cast<SvtJxsErrorType_t>(status);
}
''']
    for name in ["Topology_Tests_resolutions","Topology_Tests420_5_2","Invalid_SliceHeight",
                 "proxy_mode_sampling_support","proxy_mode_resolutions"]:
        text.append(clone(source,"TestPi",name,"Rust_"+name,
            {"pi_t":"RustPi","pi_compute":"rust_pi_compute","pi_update_proxy_mode":"rust_pi_proxy"}))
    sample=(reference/"tests/UnitTests/TestSample.cc").read_text(encoding="utf-8-sig")
    text.append(clone(sample,"SampleUT","sample_test","Rust_sample_test",{
        "pi_t":"RustPi","pi_compute":"rust_pi_compute"}))
    (output / "RustTopology.cc").write_text("\n\n".join(text)+"\n")


if __name__ == "__main__":
    generate(*map(Path,sys.argv[1:]))
