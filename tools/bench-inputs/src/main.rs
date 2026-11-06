//! Frozen benchmark input preparation; never part of timed codec calls.
use enough::Unstoppable;
use std::{fs, path::Path};
use zenpixels_convert::PixelBufferConvertTypedExt;
use zenresize::{Filter, PixelDescriptor, ResizeConfig, Resizer};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = std::env::args().collect();
    assert_eq!(a.len(), 4, "source-dir selection.tsv output-dir");
    let corpus = codec_corpus::Corpus::new()?;
    let source = corpus.local_path(&a[1])?;
    let dest = Path::new(&a[3]);
    fs::create_dir_all(dest)?;
    println!("id\tclass\twidth\theight\tlong_edge\tpath");
    for row in fs::read_to_string(&a[2])?.lines().skip(1) {
        let f: Vec<_> = row.split('\t').collect();
        let png = fs::read(source.join(f[2]))?;
        let image = zenpng::decode(&png, &zenpng::PngDecodeConfig::default(), &Unstoppable)?;
        let rgba = image.pixels.to_rgba8().copy_to_contiguous_bytes();
        assert!(
            rgba.chunks_exact(4).all(|p| p[3] == 255),
            "transparent input {}",
            f[0]
        );
        let rgb = image.pixels.to_rgb8().copy_to_contiguous_bytes();
        let (w, h) = (image.info.width, image.info.height);
        let mut previous = (0, 0);
        for edge in [64u32, 256, 1024, 4096] {
            let scale = (edge as f64 / f64::from(w.max(h))).min(1.0);
            let ow = ((f64::from(w) * scale).round() as u32 / 2 * 2).max(2);
            let oh = ((f64::from(h) * scale).round() as u32 / 2 * 2).max(2);
            if previous == (ow, oh) {
                continue;
            }
            previous = (ow, oh);
            let resized = if (w, h) == (ow, oh) {
                rgb.clone()
            } else {
                let config = ResizeConfig::builder(w, h, ow, oh)
                    .filter(Filter::Mitchell)
                    .format(PixelDescriptor::RGB8_SRGB)
                    .linear()
                    .build();
                Resizer::new(&config).resize(&rgb)
            };
            let name = format!("{}-{ow}x{oh}.rgb", f[0]);
            let path = dest.join(&name);
            assert!(!path.exists(), "preserve old inputs");
            fs::write(path, resized)?;
            println!("{}\t{}\t{ow}\t{oh}\t{edge}\t{name}", f[0], f[1]);
        }
    }
    Ok(())
}
