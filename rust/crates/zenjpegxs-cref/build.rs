use std::{env, path::PathBuf, process::Command};
fn run(c: &mut Command) {
    let status = c.status().expect("launch C oracle build");
    assert!(status.success(), "C oracle build failed: {c:?}");
}
fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("../../..")
        .canonicalize()
        .unwrap();
    let source = root.join("reference/SVT-JPEG-XS");
    assert!(
        source.join("Source/API/SvtJpegxs.h").is_file(),
        "missing pinned C reference; run just reference"
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let build = out.join("cmake");
    let lib = out.join("lib");
    run(Command::new("cmake")
        .arg("-S")
        .arg(&source)
        .arg("-B")
        .arg(&build)
        .args([
            "-G",
            "Ninja",
            "-DCMAKE_BUILD_TYPE=Release",
            "-DBUILD_SHARED_LIBS=OFF",
            "-DBUILD_APPS=OFF",
            "-DBUILD_TESTING=OFF",
            "-DNATIVE=OFF",
            "-DJPEGXS_LTO=OFF",
            "-DCMAKE_INTERPROCEDURAL_OPTIMIZATION=OFF",
        ])
        .arg(format!("-DCMAKE_OUTPUT_DIRECTORY={}", lib.display())));
    let jobs = env::var("CARGO_BUILD_JOBS").unwrap_or_else(|_| "4".into());
    run(Command::new("cmake")
        .arg("--build")
        .arg(&build)
        .arg("--parallel")
        .arg(jobs));
    let obj = out.join("bridge.o");
    run(Command::new("cc")
        .args(["-O2", "-DNDEBUG", "-std=c11", "-c", "shims/bridge.c", "-o"])
        .arg(&obj)
        .arg("-I")
        .arg(source.join("Source/API")));
    run(Command::new("ar")
        .arg("crs")
        .arg(lib.join("libxsbridge.a"))
        .arg(obj));
    let obj2 = out.join("kernels.o");
    run(Command::new("cc")
        .args(["-O2", "-DNDEBUG", "-std=c11", "-c", "shims/kernels.c", "-o"])
        .arg(&obj2));
    run(Command::new("ar")
        .arg("crs")
        .arg(lib.join("libxsbridge.a"))
        .arg(obj2));
    println!("cargo:rerun-if-changed=shims/kernels.c");
    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=static=xsbridge");
    println!("cargo:rustc-link-lib=static=SvtJpegxs");
    // CMake's platform dependency is pthread+m on Linux.
    println!("cargo:rustc-link-lib=pthread");
    println!("cargo:rustc-link-lib=m");
    println!("cargo:rerun-if-changed=shims/bridge.c");
    println!("cargo:rerun-if-changed={}", source.join("Source").display());
}
