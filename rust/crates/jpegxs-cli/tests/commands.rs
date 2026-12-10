#![forbid(unsafe_code)]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};
fn root(label: &str) -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .expect("HOME or USERPROFILE");
    let path = PathBuf::from(home).join("tmp").join(format!(
        "jpegxs-cli-test-{label}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}
fn invoke(encode: bool, args: &[&str]) -> Output {
    Command::new(if encode {
        env!("CARGO_BIN_EXE_jpegxs-enc")
    } else {
        env!("CARGO_BIN_EXE_jpegxs-dec")
    })
    .args(args)
    .output()
    .unwrap()
}
fn ok(out: Output) -> Output {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}
fn enc_args<'a>(input: &'a str, output: &'a str) -> Vec<&'a str> {
    vec![
        "-i",
        input,
        "-b",
        output,
        "-w",
        "64",
        "-h",
        "64",
        "--colour-format",
        "rgb",
        "--input-depth",
        "8",
        "--lossless",
        "1",
        "--coding-raw",
        "0",
        "-v",
        "0",
    ]
}
#[test]
fn lossless_multiframe_replay_and_unicode_paths() {
    let r = root("replay");
    let input = r.join("源 pixels.raw");
    let stream = r.join("video.jxs");
    let decoded = r.join("decoded.raw");
    let raw: Vec<u8> = (0..64 * 64 * 3 * 2)
        .map(|i| ((i * 31 + i / 83) % 256) as u8)
        .collect();
    fs::write(&input, &raw).unwrap();
    let mut a = enc_args(input.to_str().unwrap(), stream.to_str().unwrap());
    a.extend(["-n", "3"]);
    ok(invoke(true, &a));
    ok(invoke(
        false,
        &[
            "-i",
            stream.to_str().unwrap(),
            "-o",
            decoded.to_str().unwrap(),
            "-v",
            "0",
        ],
    ));
    let expected = [raw.as_slice(), &raw[..raw.len() / 2]].concat();
    assert_eq!(fs::read(decoded).unwrap(), expected);
}
#[test]
fn header_search_and_decoder_replay() {
    let r = root("search");
    let input = r.join("in.raw");
    let stream = r.join("one.jxs");
    let prefixed = r.join("prefix.jxs");
    let out = r.join("out.raw");
    let raw = vec![123; 64 * 64 * 3];
    fs::write(&input, &raw).unwrap();
    ok(invoke(
        true,
        &enc_args(input.to_str().unwrap(), stream.to_str().unwrap()),
    ));
    fs::write(
        &prefixed,
        [b"prefix".as_slice(), &fs::read(&stream).unwrap()].concat(),
    )
    .unwrap();
    assert!(
        !invoke(false, &["-i", prefixed.to_str().unwrap(), "-v", "0"])
            .status
            .success()
    );
    ok(invoke(
        false,
        &[
            "-i",
            prefixed.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
            "--find-bitstream-header",
            "-n",
            "2",
            "-v",
            "0",
        ],
    ));
    assert_eq!(fs::read(out).unwrap(), raw.repeat(2));
}
#[test]
fn input_aliases_never_truncate_input() {
    let r = root("alias");
    let input = r.join("in.raw");
    let alias = r.join("alias.raw");
    let raw = vec![91; 64 * 64 * 3];
    fs::write(&input, &raw).unwrap();
    fs::hard_link(&input, &alias).unwrap();
    for path in [&input, &alias] {
        let result = invoke(
            true,
            &enc_args(input.to_str().unwrap(), path.to_str().unwrap()),
        );
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("input file"));
        assert_eq!(fs::read(&input).unwrap(), raw);
    }
}
#[test]
fn packet_and_frame_bytes_and_pixels_match() {
    let r = root("packets");
    let input = r.join("in.raw");
    let a = r.join("frame.jxs");
    let b = r.join("packet.jxs");
    let x = r.join("frame.raw");
    let y = r.join("packet.raw");
    fs::write(
        &input,
        (0..64 * 64 * 3).map(|i| (i * 13) as u8).collect::<Vec<_>>(),
    )
    .unwrap();
    for (stream, mode) in [(&a, "0"), (&b, "1")] {
        ok(invoke(
            true,
            &[
                "-i",
                input.to_str().unwrap(),
                "-b",
                stream.to_str().unwrap(),
                "-w",
                "64",
                "-h",
                "64",
                "--colour-format",
                "rgb",
                "--input-depth",
                "8",
                "--bpp",
                "8",
                "--packetization-mode",
                mode,
                "--lp",
                "4",
                "--asm",
                "c",
                "-v",
                "0",
            ],
        ));
    }
    assert_eq!(fs::read(&a).unwrap(), fs::read(&b).unwrap());
    for (out, mode) in [(&x, "0"), (&y, "1")] {
        ok(invoke(
            false,
            &[
                "-i",
                a.to_str().unwrap(),
                "-o",
                out.to_str().unwrap(),
                "--packetization-mode",
                mode,
                "--lp",
                "4",
                "--asm",
                "c",
                "-v",
                "0",
            ],
        ));
    }
    assert_eq!(fs::read(x).unwrap(), fs::read(y).unwrap());
}
#[test]
fn helpful_help_errors_and_backend_identity() {
    for encode in [false, true] {
        let help = String::from_utf8(ok(invoke(encode, &["--help"])).stdout).unwrap();
        assert!(help.contains("--asm"));
        assert!(help.contains("--lp"));
        assert!(help.contains("transcoding"));
        assert!(
            String::from_utf8(ok(invoke(encode, &["--version"])).stdout)
                .unwrap()
                .contains("Rust")
        );
    }
    let e = invoke(true, &["--colour-fomat", "rgb"]);
    assert_eq!(e.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&e.stderr).contains("Did you mean --colour-format"));
}
#[test]
fn partial_and_empty_streams_fail_without_forced_success() {
    let r = root("truncated");
    let input = r.join("in.raw");
    let stream = r.join("out.jxs");
    fs::write(&input, vec![80; 64 * 64 * 3]).unwrap();
    ok(invoke(
        true,
        &enc_args(input.to_str().unwrap(), stream.to_str().unwrap()),
    ));
    let bytes = fs::read(&stream).unwrap();
    fs::write(&stream, &bytes[..bytes.len() - 1]).unwrap();
    for force in ["0", "1"] {
        assert!(
            !invoke(
                false,
                &[
                    "-i",
                    stream.to_str().unwrap(),
                    "--force-decode",
                    force,
                    "-v",
                    "0"
                ]
            )
            .status
            .success()
        );
    }
    fs::write(&stream, []).unwrap();
    assert!(
        !invoke(false, &["-i", stream.to_str().unwrap(), "-v", "0"])
            .status
            .success()
    );
}

#[test]
fn force_decode_attempts_checked_decoder_after_bad_length() {
    let r = root("force");
    let input = r.join("in.raw");
    let stream = r.join("wrong-length.jxs");
    let decoded = r.join("out.raw");
    let raw = vec![77; 64 * 64 * 3];
    fs::write(&input, &raw).unwrap();
    ok(invoke(
        true,
        &enc_args(input.to_str().unwrap(), stream.to_str().unwrap()),
    ));
    let mut bytes = fs::read(&stream).unwrap();
    let pih = bytes.windows(2).position(|w| w == [0xff, 0x12]).unwrap();
    bytes[pih + 4..pih + 8].copy_from_slice(&1u32.to_be_bytes());
    fs::write(&stream, bytes).unwrap();
    assert!(
        !invoke(false, &["-i", stream.to_str().unwrap(), "-v", "0"])
            .status
            .success()
    );
    ok(invoke(
        false,
        &[
            "-i",
            stream.to_str().unwrap(),
            "-o",
            decoded.to_str().unwrap(),
            "--force-decode",
            "1",
            "-v",
            "0",
        ],
    ));
    assert_eq!(fs::read(decoded).unwrap(), raw);
}

#[test]
fn signaled_fps_and_conformance_declarations_are_emitted() {
    let r = root("declarations");
    let input = r.join("in.raw");
    let stream = r.join("out.jxs");
    fs::write(&input, vec![80; 64 * 64 * 3]).unwrap();
    ok(invoke(
        true,
        &[
            "-i",
            input.to_str().unwrap(),
            "-b",
            stream.to_str().unwrap(),
            "-w",
            "64",
            "-h",
            "64",
            "--colour-format",
            "rgb",
            "--input-depth",
            "8",
            "--bpp",
            "8",
            "--fps",
            "30000/1001",
            "-n",
            "1",
            "-v",
            "0",
        ],
    ));
    let bytes = fs::read(&stream).unwrap();
    let pih = bytes
        .windows(2)
        .position(|w| w == [0xff, 0x12])
        .expect("PIH marker");
    let ppih = u16::from_be_bytes([bytes[pih + 8], bytes[pih + 9]]);
    let plev = u16::from_be_bytes([bytes[pih + 10], bytes[pih + 11]]);
    assert_eq!(ppih, 0x4a44, "default Rl=1 RGB stream is CHigh 444.12");
    assert_eq!(
        plev,
        (1 << 10) | 12,
        "30000/1001 fps selects 1k-1 and the 9bpp sublevel"
    );
}

#[test]
fn pacing_and_band_diagnostics() {
    let r = root("paced");
    let input = r.join("in.raw");
    let stream = r.join("out.jxs");
    fs::write(&input, vec![50; 64 * 64 * 3]).unwrap();
    let mut args = enc_args(input.to_str().unwrap(), stream.to_str().unwrap());
    args.extend(["-n", "2", "--limit-fps", "20", "--show-bands", "1"]);
    let start = std::time::Instant::now();
    let out = ok(invoke(true, &args));
    assert!(start.elapsed() >= std::time::Duration::from_millis(40));
    assert!(String::from_utf8_lossy(&out.stderr).contains("band 0: gain="));
}

#[test]
fn replay_fails_if_input_becomes_empty() {
    use std::process::Stdio;
    let r = root("changed-input");
    let input = r.join("in.raw");
    let stream = r.join("one.jxs");
    let decoded = r.join("out.raw");
    let raw = vec![60; 64 * 64 * 3];
    fs::write(&input, &raw).unwrap();
    ok(invoke(
        true,
        &enc_args(input.to_str().unwrap(), stream.to_str().unwrap()),
    ));
    let mut child = Command::new(env!("CARGO_BIN_EXE_jpegxs-dec"))
        .args([
            "-i",
            stream.to_str().unwrap(),
            "-o",
            decoded.to_str().unwrap(),
            "-n",
            "3",
            "--limit-fps",
            "1",
            "-v",
            "0",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while fs::metadata(&decoded).map_or(0, |m| m.len()) < raw.len() as u64 {
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("first frame was not written before the test deadline");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    fs::OpenOptions::new()
        .write(true)
        .open(&stream)
        .unwrap()
        .set_len(0)
        .unwrap();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(!status.success());
            assert_eq!(fs::read(&decoded).unwrap(), raw);
            break;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("decoder did not fail after the replay input became empty");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
