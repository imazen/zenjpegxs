use std::{
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    process::Command,
};
fn base_revision() -> String {
    env::var("XS_C_ORACLE_REVISION").unwrap_or_else(|_| {
        include_str!("../../../reference/upstream-revision.txt")
            .trim()
            .to_owned()
    })
}
fn copy_source(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).expect("create oracle source copy");
    for entry in fs::read_dir(source).expect("read oracle source") {
        let entry = entry.expect("read oracle entry");
        if entry.file_name() == ".git" || entry.file_name() == ".jj" {
            continue;
        }
        let target = destination.join(entry.file_name());
        if entry.file_type().expect("oracle entry type").is_dir() {
            copy_source(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copy oracle source file");
        }
    }
}
fn patched_source(source: &Path, out: &Path, patches: &[PathBuf]) -> PathBuf {
    let mut key = DefaultHasher::new();
    base_revision().hash(&mut key);
    b"-fwrapv".hash(&mut key);
    // CMake caches absolute paths, including a shared target directory alias.
    out.hash(&mut key);
    for patch in patches {
        fs::read(patch)
            .expect("read explicit oracle patch")
            .hash(&mut key);
    }
    // A cache key only; immutable upstream blobs are verified by just verify-reference.
    let destination = out.join(format!("source-sd-tail-{:016x}", key.finish()));
    let stamp = destination.join(".zenjpegxs-patch-applied");
    if !destination.exists() {
        copy_source(source, &destination);
        let decoder = destination.join("Source/Lib/Decoder/Codec/Decoder.c");
        let mut permissions = fs::metadata(&decoder)
            .expect("copied decoder permissions")
            .permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(permissions.mode() | 0o200);
        }
        #[cfg(not(unix))]
        permissions.set_readonly(false);
        fs::set_permissions(&decoder, permissions).expect("make copied decoder patchable");
        for patch in patches {
            run(Command::new("patch")
                .args(["--batch", "--forward", "--fuzz=0", "-p1", "-d"])
                .arg(&destination)
                .arg("-i")
                .arg(patch));
        }
        fs::write(&stamp, base_revision()).expect("record completed oracle patch");
    }
    assert_eq!(
        fs::read_to_string(&stamp)
            .expect("incomplete oracle source copy; preserve it and use a fresh OUT_DIR"),
        base_revision()
    );
    destination
}

fn run(c: &mut Command) {
    let status = c.status().expect("launch C oracle build");
    assert!(status.success(), "C oracle build failed: {c:?}");
}
fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("../../..")
        .canonicalize()
        .unwrap();
    for name in [
        "XS_C_ORACLE_SOURCE",
        "XS_C_ORACLE_REVISION",
        "XS_C_ORACLE_LOCK",
        "XS_C_ORACLE_EXTRA_PATCH",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let alternative = env::var_os("XS_C_ORACLE_SOURCE");
    let source = alternative
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("reference/SVT-JPEG-XS"));
    if alternative.is_some() {
        let revision = env::var("XS_C_ORACLE_REVISION").expect("explicit C candidate revision");
        assert!(
            revision.len() == 40
                && revision
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        let lock = env::var_os("XS_C_ORACLE_LOCK").expect("explicit C candidate blob lock");
        run(Command::new("python3")
            .arg(root.join("tools/verify-reference.py"))
            .arg("--reference")
            .arg(&source)
            .arg("--revision")
            .arg(revision)
            .arg("--tree-json")
            .arg(lock));
    } else {
        assert!(
            env::var_os("XS_C_ORACLE_REVISION").is_none()
                && env::var_os("XS_C_ORACLE_LOCK").is_none(),
            "candidate revision/lock requires an explicit candidate source"
        );
    }
    assert!(
        source.join("Source/API/SvtJpegxs.h").is_file(),
        "missing pinned C reference; run just reference"
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut patches: Vec<_> = [
        "0001-copy-full-final-sd-precinct.patch",
        "0002-copy-all-sd-precinct-rows.patch",
        "0003-reconstruct-short-first-slice.patch",
    ]
    .map(|name| root.join("reference/patches").join(name))
    .into();
    if alternative.is_some() {
        // Current main already contains all three pinned-oracle corrections.
        // Require their exact reverse hunks before omitting reapplication.
        for patch in &patches {
            run(Command::new("patch")
                .args(["--batch", "--dry-run", "--reverse", "--fuzz=0", "-p1", "-d"])
                .arg(&source)
                .arg("-i")
                .arg(patch));
        }
        patches.clear();
    }
    if let Some(extra) = env::var_os("XS_C_ORACLE_EXTRA_PATCH") {
        assert!(
            alternative.is_some(),
            "extra candidate patch requires an explicit candidate source"
        );
        patches.push(PathBuf::from(extra));
    }
    let pristine_source = source;
    let source = patched_source(&pristine_source, &out, &patches);
    for patch in &patches {
        println!("cargo:rerun-if-changed={}", patch.display());
    }
    println!(
        "cargo:rerun-if-changed={}",
        root.join("reference/upstream-revision.txt").display()
    );
    let oracle_id = format!(
        "{}+{}",
        base_revision(),
        patches
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy())
            .collect::<Vec<_>>()
            .join("+")
    );
    println!("cargo:metadata=oracle_revision={oracle_id}");
    println!("cargo:rustc-env=XS_COMPILED_C_ORACLE={oracle_id}");

    let build = out.join(format!(
        "cmake-{}",
        source.file_name().unwrap().to_string_lossy()
    ));
    let lib = out.join(format!(
        "lib-{}",
        source.file_name().unwrap().to_string_lossy()
    ));
    run(Command::new("cmake")
        .arg("-S")
        .arg(&source)
        .arg("-B")
        .arg(&build)
        .args([
            "-G",
            "Ninja",
            "-DCMAKE_BUILD_TYPE=Release",
            // Match the port's existing wrapping contract at signed i32 edges.
            // Clang otherwise optimizes overflowing scalar C differently.
            "-DCMAKE_C_FLAGS=-fwrapv",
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
        .args([
            "-O2",
            "-DNDEBUG",
            "-fwrapv",
            "-std=c11",
            "-c",
            "shims/bridge.c",
            "-o",
        ])
        .arg(&obj)
        .arg("-I")
        .arg(source.join("Source/API")));
    run(Command::new("ar")
        .arg("crs")
        .arg(lib.join("libxsbridge.a"))
        .arg(obj));
    let obj2 = out.join("kernels.o");
    run(Command::new("cc")
        .args([
            "-O2",
            "-DNDEBUG",
            "-fwrapv",
            "-std=c11",
            "-c",
            "shims/kernels.c",
            "-o",
        ])
        .arg(&obj2)
        .arg("-I")
        .arg(source.join("Source/API"))
        .arg("-I")
        .arg(source.join("Source/Lib/Common/Codec"))
        .arg("-I")
        .arg(source.join("Source/Lib/Decoder/Codec")));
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
    println!("cargo:rerun-if-changed=shims/bench.c");
    println!(
        "cargo:rerun-if-changed={}",
        pristine_source.join("Source").display()
    );
}
