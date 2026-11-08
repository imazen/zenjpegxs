//! Fetch ISO edition 3 reference/conformance resources using codec-corpus.
use std::{error::Error, path::PathBuf, time::Duration};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(
        args.next()
            .ok_or("usage: fetch_iso_reference <dedicated-cache-root> [reference|conformance|parser|difftest|buffer-checker]")?,
    );
    let kind = args.next().unwrap_or_else(|| "reference".into());
    if args.next().is_some() {
        return Err("unexpected extra argument".into());
    }
    // A dedicated cache and disabled expiry preserve existing corpus artifacts.
    let corpus = codec_corpus::Corpus::with_cache_root(&root)?.with_max_age(Duration::MAX);
    let (id, url) = match kind.to_str().ok_or("resource name must be UTF-8")? {
        "reference" => (
            "iso-iec-21122-5-ed3",
            "https://standards.iso.org/iso-iec/21122/-5/ed-3/en/ISO_IEC_21122-5_ED-3.zip",
        ),
        "conformance" => (
            "iso-iec-21122-4-ed3-tests",
            "https://standards.iso.org/iso-iec/21122/-4/ed-3/en/tests.zip",
        ),
        "parser" => (
            "iso-iec-21122-4-ed3-parser",
            "https://standards.iso.org/iso-iec/21122/-4/ed-3/en/codestream-parser.zip",
        ),
        "difftest" => (
            "iso-iec-21122-4-ed3-difftest",
            "https://standards.iso.org/iso-iec/21122/-4/ed-3/en/difftest.zip",
        ),
        "buffer-checker" => (
            "iso-iec-21122-4-ed3-buffer-checker",
            "https://standards.iso.org/iso-iec/21122/-4/ed-3/en/buffermodelchecker.zip",
        ),
        _ => return Err("unknown ISO resource".into()),
    };
    let path = corpus.zip_url(id, url)?;
    println!("{}", path.display());
    Ok(())
}
