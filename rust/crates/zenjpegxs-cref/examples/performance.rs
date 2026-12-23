//! Persistent, synchronous frame calls; input preparation and session setup are untimed.
use jpeg_xs::raw::*;
use jpeg_xs::*;
use std::{cell::RefCell, ffi::c_void, sync::Arc, time::Duration};
#[path = "performance/profiling.rs"]
mod profiling;
unsafe extern "C" {
    fn xs_bench_encoder_new(v: *const u32, capacity: *mut u32, error: *mut i32) -> *mut c_void;
    fn xs_bench_encode(
        ctx: *mut c_void,
        planes: *const *const u8,
        lengths: *const u32,
        strides: *const u32,
        out: *mut u8,
        capacity: u32,
        used: *mut u32,
    ) -> i32;
    fn xs_bench_encoder_free(ctx: *mut c_void);
    fn xs_bench_decoder_new(
        stream: *const u8,
        len: usize,
        threads: u32,
        error: *mut i32,
    ) -> *mut c_void;
    fn xs_bench_decode(
        ctx: *mut c_void,
        stream: *const u8,
        len: usize,
        planes: *const *mut u8,
        lengths: *const u32,
        strides: *const u32,
    ) -> i32;
    fn xs_bench_decoder_free(ctx: *mut c_void);
}
struct CEncoder {
    ptr: *mut c_void,
    capacity: usize,
}
impl CEncoder {
    fn new(cfg: &[u32; 25]) -> Self {
        let (mut capacity, mut e) = (0, 0);
        // SAFETY: the constructor reads 25 values synchronously and returns an owned session.
        let ptr = unsafe { xs_bench_encoder_new(cfg.as_ptr(), &mut capacity, &mut e) };
        assert_eq!(e, 0, "C encoder init {e:x}");
        assert!(!ptr.is_null());
        Self {
            ptr,
            capacity: capacity as usize,
        }
    }
    fn encode(&mut self, input: &[Vec<u8>; 4], stride: [u32; 4], out: &mut [u8]) -> usize {
        let p = input.each_ref().map(|v| v.as_ptr());
        let lengths = input.each_ref().map(|v| u32::try_from(v.len()).unwrap());
        let mut used = 0;
        // SAFETY: allocations remain valid until blocking send/get completes; only this thread owns the session.
        let e = unsafe {
            xs_bench_encode(
                self.ptr,
                p.as_ptr(),
                lengths.as_ptr(),
                stride.as_ptr(),
                out.as_mut_ptr(),
                out.len().try_into().unwrap(),
                &mut used,
            )
        };
        assert_eq!(e, 0, "C encode {e:x}");
        assert!(used as usize <= out.len());
        used as usize
    }
}
impl Drop for CEncoder {
    fn drop(&mut self) {
        // SAFETY: unique constructor result, no outstanding frame; close joins the workers.
        unsafe { xs_bench_encoder_free(self.ptr) }
    }
}
struct CDecoder(*mut c_void);
impl CDecoder {
    fn new(stream: &[u8], threads: u32) -> Self {
        let mut e = 0;
        // SAFETY: init reads a live stream synchronously and returns an owned session.
        let p = unsafe { xs_bench_decoder_new(stream.as_ptr(), stream.len(), threads, &mut e) };
        assert_eq!(e, 0, "C decoder init {e:x}");
        assert!(!p.is_null());
        Self(p)
    }
    fn decode(&mut self, stream: &[u8], out: &mut [Vec<u8>; 4], stride: [u32; 4]) {
        let lengths = out.each_ref().map(|v| u32::try_from(v.len()).unwrap());
        let p = out.each_mut().map(|v| v.as_mut_ptr());
        // SAFETY: distinct writable planes are correctly sized; blocking get completes before returning.
        let e = unsafe {
            xs_bench_decode(
                self.0,
                stream.as_ptr(),
                stream.len(),
                p.as_ptr(),
                lengths.as_ptr(),
                stride.as_ptr(),
            )
        };
        assert_eq!(e, 0, "C decode {e:x}");
    }
}
impl Drop for CDecoder {
    fn drop(&mut self) {
        // SAFETY: unique owned session, no outstanding frames.
        unsafe { xs_bench_decoder_free(self.0) }
    }
}
fn src(input: &[Vec<u8>; 4], w: usize) -> PlanesRef<'_> {
    PlanesRef::U8(std::array::from_fn(|c| {
        (input[c].as_slice(), if c < 3 { w } else { 0 })
    }))
}
fn decode(d: &mut Decoder, stream: &[u8], out: &mut [Vec<u8>; 4], w: usize) {
    let [a, b, c, e] = out.each_mut().map(|p| p.as_mut_slice());
    d.decode_raw(stream, PlanesMut::U8([(a, w), (b, w), (c, w), (e, 0)]))
        .unwrap();
}
fn group(g: &mut zenbench::BenchGroup) {
    g.config()
        .min_rounds(30)
        .max_rounds(30)
        .auto_rounds(false)
        .warmup_time(Duration::from_millis(100))
        .max_time(Duration::from_secs(120))
        .max_wall_time(Duration::from_secs(180))
        .min_sample_ns(5_000_000)
        .bootstrap_resamples(1000);
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    assert_eq!(
        a.len(),
        10,
        "input.rgb width height bpp profile threads cpus result.json stream.jxs"
    );
    let oracle_record = std::path::Path::new(&a[8])
        .parent()
        .unwrap()
        .join("c-oracle.json");
    std::fs::write(
        oracle_record,
        format!(
            "{{\"oracle_revision\":{:?}}}\n",
            env!("XS_COMPILED_C_ORACLE")
        ),
    )
    .unwrap();
    let w: usize = a[2].parse().unwrap();
    let h: usize = a[3].parse().unwrap();
    let bpp: u32 = a[4].parse().unwrap();
    let profile: u32 = a[5].parse().unwrap();
    let threads: usize = a[6].parse().unwrap();
    let cores: Vec<usize> = a[7].split(',').map(|s| s.parse().unwrap()).collect();
    let _affinity = zenbench::platform::pin_current_thread(&cores).unwrap();
    let rgb = std::fs::read(&a[1]).unwrap();
    assert_eq!(rgb.len(), w * h * 3);
    let input = Arc::new(std::array::from_fn::<_, 4, _>(|c| {
        if c < 3 {
            rgb.as_chunks::<3>().0.iter().map(|p| p[c]).collect()
        } else {
            vec![]
        }
    }));
    let uniform = std::env::var_os("XS_BENCH_UNIFORM").is_some();
    let lossless = std::env::var_os("XS_BENCH_LOSSLESS").is_some();
    assert!(!(uniform && lossless), "choose one explicit benchmark mode");
    let cfg = EncoderSessionConfig {
        lossless,
        quantization: if uniform {
            QuantType::Uniform
        } else {
            QuantType::Deadzone
        },
        width: w as u32,
        height: h as u32,
        bit_depth: 8,
        format: ColourFormat::Rgb,
        color_transform: profile == 0,
        bpp_numerator: bpp,
        cpu_profile: if profile == 0 {
            CpuProfile::LowLatency
        } else {
            CpuProfile::LowCpu
        },
        threads,
        ..Default::default()
    };
    let mut ccfg = [
        w as u32,
        h as u32,
        8,
        8,
        bpp,
        1,
        2,
        5,
        16,
        0,
        1,
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        (profile == 0) as u32,
        profile,
        threads as u32,
        0,
        0,
        0xffff,
        1,
    ];
    ccfg[9] = uniform as u32;
    ccfg[16] = lossless as u32;
    let stride = [w as u32, w as u32, w as u32, 0];
    if std::env::var_os("XS_PROFILE_ARM").is_some() {
        let arm = std::env::var("XS_PROFILE_ARM").expect("UTF-8 profiling arm");
        profiling::run(&arm, &a, &cfg, &ccfg, &input);
        return;
    }
    // This call anchors the bridge's native link metadata, and independently checks its persistent variant.
    let expected = zenjpegxs_cref::encode(&ccfg, &input, stride).unwrap();
    let mut ce = CEncoder::new(&ccfg);
    let allowed = std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find(|l| l.starts_with("Cpus_allowed_list:"))
        .unwrap()
        .to_string();
    let mut live_threads = 0;
    for task in std::fs::read_dir("/proc/self/task").unwrap() {
        let path = task.unwrap().path().join("status");
        let status = match std::fs::read_to_string(&path) {
            Ok(status) => status,
            // A joined thread can disappear while procfs is being enumerated.
            // Its affinity no longer matters; every live thread is still checked.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => panic!("read {}: {e}", path.display()),
        };
        live_threads += 1;
        assert_eq!(
            status
                .lines()
                .find(|l| l.starts_with("Cpus_allowed_list:"))
                .unwrap(),
            allowed,
            "C worker affinity"
        );
    }
    assert!(live_threads > 1, "C session must have live workers");
    println!("Verified inherited C worker affinity: {allowed} ({live_threads} live threads)");
    let mut out = vec![0; ce.capacity];
    let used = ce.encode(&input, stride, &mut out);
    assert_eq!(&out[..used], expected);
    drop(ce);
    let mut re = EncoderSession::new(cfg.clone()).unwrap();
    assert_eq!(re.encode(src(&input, w)).unwrap().data, expected);
    drop(re);
    let stream = Arc::new(expected);
    let dc = DecoderConfig {
        threads,
        ..Default::default()
    };
    let mut rd = Decoder::new(&stream, dc).unwrap();
    let blank: [Vec<u8>; 4] = std::array::from_fn(|c| if c < 3 { vec![0; w * h] } else { vec![] });
    let mut rp = blank.clone();
    decode(&mut rd, &stream, &mut rp, w);
    let mut cd = CDecoder::new(&stream, threads as u32);
    let mut cp = blank.clone();
    cd.decode(&stream, &mut cp, stride);
    assert_eq!(rp, cp);
    drop(cd);
    assert!(
        !std::path::Path::new(&a[9]).exists(),
        "preserve previous stream"
    );
    std::fs::write(&a[9], &*stream).unwrap();
    // Native handles stay on their creating thread; no Send assertion for FFI state.
    type EncoderSlots = [Option<(CEncoder, Vec<u8>)>; 2];
    thread_local! {
        static C_ENCODERS: RefCell<EncoderSlots> = const { RefCell::new([None, None]) };
        static C_DECODER: RefCell<Option<CDecoder>> = const { RefCell::new(None) };
    }
    let result = zenbench::run(|suite| {
        suite.group("encode", |g| {
            group(g);
            g.affinity(&cores);
            // Opt in explicitly: historical five-arm runs retain their protocol.
            if std::env::var_os("XS_BENCH_REUSE_OUTPUT").is_some() {
                let input = input.clone();
                let stream = stream.clone();
                let cfg = cfg.clone();
                let mut session = None;
                g.bench("Rust/reuse-output", move |b| {
                    let (e, frame) = session.get_or_insert_with(|| {
                        let mut e = EncoderSession::new(cfg.clone()).unwrap();
                        let frame = e.encode(src(&input, w)).unwrap();
                        assert_eq!(frame.data, &**stream);
                        (e, frame)
                    });
                    b.iter(|| {
                        e.encode_into(src(&input, w), frame).unwrap();
                        std::hint::black_box(&*frame);
                    });
                    assert_eq!(frame.data, &**stream);
                });
            }
            for owned in [false, true] {
                let input = input.clone();
                let stream = stream.clone();
                g.bench(
                    if owned {
                        "C/owned-output"
                    } else {
                        "C/reuse-output"
                    },
                    move |b| {
                        C_ENCODERS.with_borrow_mut(|slots| {
                            let (c, out) = slots[usize::from(owned)].get_or_insert_with(|| {
                                let mut c = CEncoder::new(&ccfg);
                                let mut out = vec![0; c.capacity];
                                let n = c.encode(&input, stride, &mut out);
                                assert_eq!(&out[..n], &**stream);
                                (c, out)
                            });
                            if owned {
                                b.iter(|| {
                                    let mut out = vec![0; c.capacity];
                                    let n = c.encode(&input, stride, &mut out);
                                    out.truncate(n);
                                    out
                                });
                            } else {
                                b.iter(|| c.encode(&input, stride, out));
                            }
                        });
                    },
                );
            }
            // The reuse-only protocol retains one Rust session per process,
            // matching the original benchmark's session lifetime/count.
            if std::env::var("XS_BENCH_REUSE_OUTPUT").as_deref() != Ok("only") {
                let input = input.clone();
                let stream = stream.clone();
                let mut encoder = None;
                g.bench("Rust/owned-output", move |b| {
                    let e = encoder.get_or_insert_with(|| {
                        let mut e = EncoderSession::new(cfg.clone()).unwrap();
                        assert_eq!(e.encode(src(&input, w)).unwrap().data, &**stream);
                        e
                    });
                    b.iter(|| e.encode(src(&input, w)).unwrap());
                });
            }
        });
        suite.group("decode", |g| {
            group(g);
            g.affinity(&cores);
            let stream1 = stream.clone();
            let mut blank1 = blank.clone();
            let expected = rp.clone();
            g.bench("C/reuse-output", move |b| {
                C_DECODER.with_borrow_mut(|slot| {
                    let d = slot.get_or_insert_with(|| {
                        let mut d = CDecoder::new(&stream1, threads as u32);
                        d.decode(&stream1, &mut blank1, stride);
                        assert_eq!(blank1, expected);
                        d
                    });
                    b.iter(|| d.decode(&stream1, &mut blank1, stride));
                });
            });
            let stream = stream.clone();
            let mut out = blank.clone();
            let mut decoder = None;
            g.bench("Rust/reuse-output", move |b| {
                let d = decoder.get_or_insert_with(|| {
                    let mut d = Decoder::new(&stream, dc).unwrap();
                    decode(&mut d, &stream, &mut out, w);
                    assert_eq!(out, rp);
                    d
                });
                b.iter(|| decode(d, &stream, &mut out, w));
            });
        });
    });
    C_ENCODERS.with_borrow_mut(|slots| *slots = [None, None]);
    C_DECODER.with_borrow_mut(|slot| *slot = None);
    result.save(&a[8]).unwrap();
    result.print_report();
}
