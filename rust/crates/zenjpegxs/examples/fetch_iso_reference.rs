//! Fetch ISO edition 3 reference software using the codec-corpus cache.
use std::{error::Error, path::PathBuf, time::Duration};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(
        args.next()
            .ok_or("usage: fetch_iso_reference <dedicated-cache-root>")?,
    );
    if args.next().is_some() {
        return Err("unexpected extra argument".into());
    }
    // A dedicated cache and disabled expiry preserve existing corpus artifacts.
    let corpus = codec_corpus::Corpus::with_cache_root(&root)?.with_max_age(Duration::MAX);
    let path = corpus.zip_url(
        "iso-iec-21122-5-ed3",
        "https://standards.iso.org/iso-iec/21122/-5/ed-3/en/ISO_IEC_21122-5_ED-3.zip",
    )?;
    println!("{}", path.display());
    Ok(())
}
