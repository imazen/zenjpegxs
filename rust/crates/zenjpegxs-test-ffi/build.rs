//! Reuse the product module graph without exporting a testing API from it.
use std::{env, fs, path::PathBuf};

fn main() {
    let source = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("../zenjpegxs/src")
        .canonicalize()
        .unwrap();
    let library = source.join("lib.rs");
    println!("cargo:rerun-if-changed={}", library.display());
    println!("cargo:rustc-check-cfg=cfg(zenjpegxs_internal_tests)");
    println!("cargo:rustc-cfg=zenjpegxs_internal_tests");
    let mut generated = String::new();
    let mut attributes = Vec::new();
    let mut modules = 0;
    for line in fs::read_to_string(library).unwrap().lines() {
        let line = line.trim();
        if line.starts_with("#[") {
            attributes.push(line.to_owned());
        } else if let Some(name) = line.strip_prefix("mod ").and_then(|s| s.strip_suffix(';')) {
            assert!(name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
            let file = source.join(format!("{name}.rs"));
            assert!(file.is_file(), "update module graph generator for {name}");
            for attribute in attributes.drain(..) {
                generated.push_str(&format!("{attribute}\n"));
            }
            // The FFI boundary may use unsafe; the actual implementation may not.
            generated.push_str("#[forbid(unsafe_code)]\n");
            if name == "types" {
                generated.push_str("#[allow(clippy::enum_variant_names)]\n");
            }
            generated.push_str(&format!(
                "#[path = {:?}]\nmod {name};\n",
                file.to_str().unwrap()
            ));
            modules += 1;
        } else if !line.is_empty() && !line.starts_with("//") {
            attributes.clear();
        }
    }
    assert!(modules > 0, "product module declarations were not found");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("codec_modules.rs"),
        generated,
    )
    .unwrap();
}
