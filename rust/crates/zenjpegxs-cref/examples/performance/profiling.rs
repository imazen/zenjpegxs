//! Test-only isolated profiler driver. No clocks or instrumentation in the codec.
use super::*;
use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
};
struct Control(Option<(File, BufReader<File>)>);
impl Control {
    fn new() -> Self {
        match (
            std::env::var_os("XS_PERF_CONTROL"),
            std::env::var_os("XS_PERF_ACK"),
        ) {
            (None, None) => Self(None),
            (Some(control), Some(ack)) => Self(Some((
                OpenOptions::new().write(true).open(control).unwrap(),
                BufReader::new(File::open(ack).unwrap()),
            ))),
            _ => panic!("XS_PERF_CONTROL and XS_PERF_ACK must be provided together"),
        }
    }
    fn send(&mut self, command: &str) {
        if let Some((control, ack)) = &mut self.0 {
            writeln!(control, "{command}").unwrap();
            control.flush().unwrap();
            let mut response = String::new();
            ack.read_line(&mut response).unwrap();
            assert_eq!(
                response.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace()),
                "ack"
            );
        }
    }
}
fn frames(control: &mut Control, n: usize, mut operation: impl FnMut()) {
    #[cfg(feature = "profiling-coz")]
    coz::thread_init();
    control.send("enable");
    for _ in 0..n {
        operation();
        #[cfg(feature = "profiling-coz")]
        coz::progress!("jpegxs-frame");
    }
    control.send("disable");
}
pub(super) fn run(
    arm: &str,
    args: &[String],
    cfg: &EncoderSessionConfig,
    ccfg: &[u32; 25],
    input: &[Vec<u8>; 4],
) {
    let n: usize = std::env::var("XS_PROFILE_FRAMES")
        .unwrap_or_else(|_| "300".into())
        .parse()
        .unwrap();
    assert!(n > 0);
    let w = cfg.width as usize;
    let h = cfg.height as usize;
    let stride = [w as u32, w as u32, w as u32, 0];
    // A frozen, previously parity-gated stream is read, never regenerated under a profiler.
    let stream = std::fs::read(&args[9]).unwrap();
    if let Some(path) = std::env::var_os("XS_PROFILE_PID_FILE") {
        std::fs::write(path, std::process::id().to_string()).unwrap();
    }
    let blank = || std::array::from_fn::<_, 4, _>(|c| if c < 3 { vec![0; w * h] } else { vec![] });
    if arm == "prepare" {
        let mut d = CDecoder::new(&stream, cfg.threads as u32);
        let mut out = blank();
        d.decode(&stream, &mut out, stride);
        let file = std::env::var_os("XS_PROFILE_PIXELS").expect("XS_PROFILE_PIXELS output path");
        assert!(
            !std::path::Path::new(&file).exists(),
            "preserve pixel fixture"
        );
        std::fs::write(file, out.concat()).unwrap();
        return;
    }
    let mut control = Control::new();
    match arm {
        "rust-encode" | "rust-encode-reused" => {
            let mut encoder = EncoderSession::new(cfg.clone()).unwrap();
            let mut output = encoder.encode(src(input, w)).unwrap();
            assert_eq!(output.data, stream);
            frames(&mut control, n, || {
                if arm == "rust-encode-reused" {
                    encoder.encode_into(src(input, w), &mut output).unwrap();
                    std::hint::black_box(&output);
                } else {
                    std::hint::black_box(encoder.encode(src(input, w)).unwrap());
                }
            });
            encoder.encode_into(src(input, w), &mut output).unwrap();
            assert_eq!(output.data, stream);
        }
        "c-encode" | "c-encode-owned" => {
            let mut encoder = CEncoder::new(ccfg);
            let mut out = vec![0; encoder.capacity];
            let used = encoder.encode(input, stride, &mut out);
            assert_eq!(&out[..used], stream);
            frames(&mut control, n, || {
                if arm == "c-encode-owned" {
                    let mut frame = vec![0; encoder.capacity];
                    let used = encoder.encode(input, stride, &mut frame);
                    frame.truncate(used);
                    std::hint::black_box(frame);
                } else {
                    std::hint::black_box(encoder.encode(input, stride, &mut out));
                    std::hint::black_box(&out);
                }
            });
            let used = encoder.encode(input, stride, &mut out);
            assert_eq!(&out[..used], stream);
        }
        "rust-decode" | "c-decode" => {
            let expected = std::fs::read(
                std::env::var_os("XS_PROFILE_PIXELS").expect("XS_PROFILE_PIXELS input path"),
            )
            .unwrap();
            assert_eq!(expected.len(), 3 * w * h);
            let mut out = blank();
            if arm == "rust-decode" {
                let mut decoder = Decoder::new(
                    &stream,
                    DecoderConfig {
                        threads: cfg.threads,
                        ..Default::default()
                    },
                )
                .unwrap();
                decode(&mut decoder, &stream, &mut out, w);
                assert_eq!(out.concat(), expected);
                frames(&mut control, n, || {
                    decode(&mut decoder, &stream, &mut out, w);
                    std::hint::black_box(&out);
                });
            } else {
                let mut decoder = CDecoder::new(&stream, cfg.threads as u32);
                decoder.decode(&stream, &mut out, stride);
                assert_eq!(out.concat(), expected);
                frames(&mut control, n, || {
                    decoder.decode(&stream, &mut out, stride);
                    std::hint::black_box(&out);
                });
            }
            assert_eq!(out.concat(), expected);
        }
        _ => panic!("unknown XS_PROFILE_ARM: {arm}"),
    }
    assert!(
        !std::path::Path::new(&args[8]).exists(),
        "preserve prior profile record"
    );
    std::fs::write(&args[8],format!("{{\"arm\":\"{arm}\",\"profiled_frames\":{n},\"width\":{w},\"height\":{h},\"threads\":{},\"parity_verified\":true}}\n",cfg.threads)).unwrap();
    println!("PROFILE {arm}: {n} steady-state frames; first/final output parity verified");
}
