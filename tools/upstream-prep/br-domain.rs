//! Separate diagnostic only: Br=4/5 source copies, never a released-peer claim.
#![allow(deprecated)]
use oxideav_jpeg_xs::{decode_components,encoder};

fn bytes(v:&[u16])->Vec<u8> { v.iter().flat_map(|x|x.to_le_bytes()).collect() }

fn save(name:&str,stream:&[u8],pixels:&[u8]) {
    if let Some(dir)=std::env::var_os("JPEGXS_BR_ARTIFACT_DIR") {
        let dir=std::path::PathBuf::from(dir);
        std::fs::write(dir.join(format!("{name}-auto.jxs")),stream).unwrap();
        std::fs::write(dir.join(format!("{name}-pixels.bin")),pixels).unwrap();
    }
}

#[test]
fn every_16bit_value_in_one_lossless_plane() {
    let source:Vec<u16>=(0..=u16::MAX).collect();
    let stream=encoder::encode_planar_highbd(256,256,1,0,5,2,16,std::slice::from_ref(&source)).unwrap();
    let image=decode_components(&stream).unwrap();
    assert_eq!(image.planes[0].data,bytes(&source));
    save("full-range-16",&stream,&bytes(&source));
}

#[test]
fn every_binary_2x2_edge_pattern_with_and_without_rct() {
    for pattern in 0..16 {
        for cpih in [0,1] {
            let nc=if cpih==0 {1} else {3};
            let planes:Vec<Vec<u16>>=(0..nc).map(|c| (0..16*16).map(|i| {
                let bit=((i/16)%2)*2+i%2;
                let mask=(pattern as u32).rotate_left(c as u32);
                if mask&(1<<bit)==0 {0} else {u16::MAX}
            }).collect()).collect();
            let stream=encoder::encode_planar_highbd(16,16,nc,cpih,2,2,16,&planes)
                .unwrap_or_else(|e|panic!("pattern={pattern} cpih={cpih}: {e}"));
            let image=decode_components(&stream).unwrap();
            for (c,source) in planes.iter().enumerate() {
                assert_eq!(image.planes[c].data,bytes(source),"pattern={pattern} cpih={cpih} component={c}");
            }
            let pixels:Vec<u8>=planes.iter().flat_map(|p|bytes(p)).collect();
            save(&format!("edge-{pattern}-rct-{cpih}"),&stream,&pixels);
        }
    }
}
