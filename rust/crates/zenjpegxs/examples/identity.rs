//! Whole-frame differential gate. Arguments select explicit suites/cells, never silently skip failures.
use zenjpegxs::*;
#[derive(Clone, Debug)]
struct Cell {
    name: String,
    cfg: EncoderConfig,
    content: u32,
    pad: usize,
}
fn format_id(f: ColourFormat) -> u32 {
    match f {
        ColourFormat::Yuv420 => 2,
        ColourFormat::Yuv422 => 3,
        ColourFormat::Yuv444 => 4,
        ColourFormat::FourComponents => 5,
        ColourFormat::Gray => 1,
        ColourFormat::Yuv422Alpha => 7,
        ColourFormat::Rgb => 8,
        ColourFormat::Rgba => 9,
        ColourFormat::PackedYuv444OrRgb => 21,
        _ => unreachable!(),
    }
}
fn c_config(c: &EncoderConfig, all: bool, threads: u32) -> [u32; 25] {
    [
        c.width,
        c.height,
        c.bit_depth as u32,
        format_id(c.format),
        c.bpp_numerator,
        c.bpp_denominator,
        c.decom_v as u32,
        c.decom_h as u32,
        c.slice_height,
        (c.quantization == QuantType::Uniform) as u32,
        match c.rate_control {
            RateControl::PerPrecinct => 0,
            RateControl::PerPrecinctMovePadding => 1,
            RateControl::PerSlice => 2,
            RateControl::PerSliceMaxRate => 3,
        },
        match c.signs {
            SignHandling::Off => 0,
            SignHandling::Fast => 1,
            SignHandling::Full => 2,
        },
        c.significance as u32,
        match c.vertical_prediction {
            VerticalPrediction::Disabled => 0,
            VerticalPrediction::ZeroResidual => 1,
            VerticalPrediction::ZeroCoefficients => 2,
        },
        c.raw_mode_disabled as u32,
        c.cap_compat as u32,
        c.lossless as u32,
        c.msb_aligned as u32,
        c.color_transform as u32,
        (c.cpu_profile == CpuProfile::LowCpu) as u32,
        threads,
        c.slice_packetization as u32,
        c.profile_override as u32,
        c.level_override as u32,
        all as u32,
    ]
}
fn base() -> EncoderConfig {
    EncoderConfig {
        width: 128,
        height: 32,
        bit_depth: 8,
        bpp_numerator: 8,
        ..Default::default()
    }
}
fn cells(suite: &str) -> Vec<Cell> {
    let mut out = Vec::new();
    let mut add = |name: String, cfg: EncoderConfig, content: u32| {
        out.push(Cell {
            name,
            cfg,
            content,
            pad: 7,
        })
    };
    match suite {
        "smoke" => {
            for v in 0..=2 {
                for content in 0..4 {
                    let mut c = base();
                    c.decom_v = v;
                    add(format!("v{v}-content{content}"), c, content);
                }
            }
            for (name, f) in [
                ("420", ColourFormat::Yuv420),
                ("422", ColourFormat::Yuv422),
                ("rgb-rct", ColourFormat::Rgb),
                ("four", ColourFormat::FourComponents),
                ("422a", ColourFormat::Yuv422Alpha),
                ("packed", ColourFormat::PackedYuv444OrRgb),
            ] {
                let mut c = base();
                c.format = f;
                c.color_transform = f == ColourFormat::Rgb;
                add(name.into(), c, 1);
            }
            for depth in [10, 12, 14] {
                let mut c = base();
                c.bit_depth = depth;
                add(format!("depth{depth}"), c, 1);
            }
            for rc in [
                RateControl::PerPrecinct,
                RateControl::PerSlice,
                RateControl::PerSliceMaxRate,
            ] {
                let mut c = base();
                c.rate_control = rc;
                add(format!("rc{rc:?}"), c, 1);
            }
            for signs in [SignHandling::Fast, SignHandling::Full] {
                let mut c = base();
                c.signs = signs;
                add(format!("signs{signs:?}"), c, 1);
            }
            for vp in [
                VerticalPrediction::ZeroResidual,
                VerticalPrediction::ZeroCoefficients,
            ] {
                let mut c = base();
                c.vertical_prediction = vp;
                add(format!("vpred{vp:?}"), c, 1);
            }
            for (name, change) in [
                ("uniform", 0),
                ("raw-off", 1),
                ("cap", 2),
                ("lossless", 3),
                ("lowcpu", 4),
                ("msb", 5),
                ("packet", 6),
                ("odd", 7),
                ("tiny", 8),
                ("short-slice", 9),
            ] {
                let mut c = base();
                match change {
                    0 => c.quantization = QuantType::Uniform,
                    1 => c.raw_mode_disabled = true,
                    2 => {
                        c.raw_mode_disabled = true;
                        c.cap_compat = true;
                    }
                    3 => c.lossless = true,
                    4 => c.cpu_profile = CpuProfile::LowCpu,
                    5 => {
                        c.bit_depth = 12;
                        c.msb_aligned = true;
                    }
                    6 => c.slice_packetization = true,
                    7 => {
                        c.width = 131;
                        c.height = 35;
                    }
                    8 => {
                        c.width = 5;
                        c.height = 3;
                        c.decom_h = 1;
                        c.decom_v = 1;
                        c.bpp_numerator = 128;
                    }
                    _ => c.slice_height = 4,
                }
                add(name.into(), c, 1);
            }
        }
        "matrix" => {
            for f in [
                ColourFormat::Yuv420,
                ColourFormat::Yuv422,
                ColourFormat::Yuv444,
                ColourFormat::Rgb,
                ColourFormat::FourComponents,
                ColourFormat::Yuv422Alpha,
                ColourFormat::PackedYuv444OrRgb,
            ] {
                for depth in [8, 10, 12, 14] {
                    for v in 0..=2 {
                        for h in 1..=5 {
                            for content in 0..4 {
                                let mut c = base();
                                c.format = f;
                                c.color_transform = f == ColourFormat::Rgb;
                                c.bit_depth = depth;
                                c.decom_v = v;
                                c.decom_h = h;
                                c.width = 128;
                                c.height = 36;
                                add(format!("{f:?}-d{depth}-v{v}h{h}-c{content}"), c, content);
                            }
                        }
                    }
                }
            }
        }
        "knobs" => {
            for rc in [
                RateControl::PerPrecinct,
                RateControl::PerPrecinctMovePadding,
                RateControl::PerSlice,
                RateControl::PerSliceMaxRate,
            ] {
                for signs in [SignHandling::Off, SignHandling::Fast, SignHandling::Full] {
                    for vp in [
                        VerticalPrediction::Disabled,
                        VerticalPrediction::ZeroResidual,
                        VerticalPrediction::ZeroCoefficients,
                    ] {
                        for sig in [false, true] {
                            for raw in [false, true] {
                                for quant in [QuantType::Deadzone, QuantType::Uniform] {
                                    for bpp in [2, 4, 8, 16, 32] {
                                        let mut c = base();
                                        c.rate_control = rc;
                                        c.signs = signs;
                                        c.vertical_prediction = vp;
                                        c.significance = sig;
                                        c.raw_mode_disabled = raw;
                                        c.quantization = quant;
                                        c.bpp_numerator = bpp;
                                        add(
                                            format!(
                                                "{rc:?}-{signs:?}-{vp:?}-sig{sig}-raw{raw}-{quant:?}-bpp{bpp}"
                                            ),
                                            c,
                                            1,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        "edges" => {
            for (w, h) in [
                (4, 2),
                (5, 3),
                (8, 4),
                (9, 5),
                (17, 6),
                (31, 7),
                (32, 8),
                (33, 9),
                (65, 17),
                (127, 31),
                (129, 33),
                (256, 65),
            ] {
                for v in 0..=2 {
                    for dh in [1, 2, 5] {
                        for slice in [1, 4, 8, 16, 128] {
                            for profile in [CpuProfile::LowLatency, CpuProfile::LowCpu] {
                                let mut c = base();
                                c.width = w;
                                c.height = h;
                                c.decom_v = v;
                                c.decom_h = dh;
                                c.slice_height = slice;
                                c.cpu_profile = profile;
                                c.bpp_numerator = if w * h < 256 { 128 } else { 16 };
                                add(format!("{w}x{h}-v{v}h{dh}-slice{slice}-{profile:?}"), c, 1);
                            }
                        }
                    }
                }
            }
        }
        "lossless" => {
            for f in [
                ColourFormat::Yuv420,
                ColourFormat::Yuv422,
                ColourFormat::Yuv444,
                ColourFormat::Rgb,
                ColourFormat::FourComponents,
                ColourFormat::Yuv422Alpha,
                ColourFormat::PackedYuv444OrRgb,
            ] {
                for depth in [8, 10, 12, 14] {
                    for v in 0..=2 {
                        for dh in [1, 2, 5] {
                            for content in 0..4 {
                                let mut c = base();
                                c.width = 128;
                                c.height = 36;
                                c.lossless = true;
                                c.format = f;
                                c.color_transform = f == ColourFormat::Rgb;
                                c.bit_depth = depth;
                                c.decom_v = v;
                                c.decom_h = dh;
                                add(
                                    format!("lossless-{f:?}-d{depth}-v{v}h{dh}-c{content}"),
                                    c,
                                    content,
                                );
                            }
                        }
                    }
                }
            }
        }
        "profiles" => {
            for f in [
                ColourFormat::Yuv420,
                ColourFormat::Yuv422,
                ColourFormat::Yuv444,
                ColourFormat::FourComponents,
                ColourFormat::Yuv422Alpha,
                ColourFormat::PackedYuv444OrRgb,
            ] {
                for depth in [8, 10, 12, 14] {
                    for v in 0..=2 {
                        for dh in [2, 5] {
                            for (w, h) in [(128, 36), (130, 35), (132, 34), (129, 33)] {
                                for slice in [4, 16] {
                                    for profile in [CpuProfile::LowLatency, CpuProfile::LowCpu] {
                                        let mut c = base();
                                        c.width = w;
                                        c.height = h;
                                        c.format = f;
                                        c.bit_depth = depth;
                                        c.decom_v = v;
                                        c.decom_h = dh;
                                        c.slice_height = slice;
                                        c.cpu_profile = profile;
                                        add(
                                            format!(
                                                "{f:?}-d{depth}-{w}x{h}-v{v}h{dh}-s{slice}-{profile:?}"
                                            ),
                                            c,
                                            1,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        _ => panic!("unknown suite {suite}; use smoke, matrix or knobs"),
    }
    out
}
type GeneratedInput = ([Vec<u16>; 4], [Vec<u8>; 4], [Vec<u8>; 4], [usize; 4]);
fn input(cell: &Cell) -> GeneratedInput {
    let c = &cell.cfg;
    let packed = c.format == ColourFormat::PackedYuv444OrRgb;
    let count = if packed {
        1
    } else if matches!(
        c.format,
        ColourFormat::FourComponents | ColourFormat::Rgba | ColourFormat::Yuv422Alpha
    ) {
        4
    } else {
        3
    };
    let mut words: [Vec<u16>; 4] = Default::default();
    let mut bytes: [Vec<u8>; 4] = Default::default();
    let mut raw: [Vec<u8>; 4] = Default::default();
    let mut strides = [0; 4];
    let mut state = 0x12345678u32;
    for p in 0..count {
        let sx = if p == 1 || p == 2 {
            if matches!(
                c.format,
                ColourFormat::Yuv420 | ColourFormat::Yuv422 | ColourFormat::Yuv422Alpha
            ) {
                2
            } else {
                1
            }
        } else {
            1
        };
        let sy = if (p == 1 || p == 2) && c.format == ColourFormat::Yuv420 {
            2
        } else {
            1
        };
        let w = c.width as usize / sx * if packed { 3 } else { 1 };
        let h = c.height as usize / sy;
        let stride = w + cell.pad;
        strides[p] = stride;
        words[p] = vec![0xa5a5; stride * h];
        bytes[p] = vec![0xa5; stride * h];
        for y in 0..h {
            for x in 0..w {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let max = (1u32 << c.bit_depth) - 1;
                let value = match cell.content {
                    0 => max / 2,
                    1 => state & max,
                    2 => ((x * 3 + y * 7 + p * 11) as u32) & max,
                    _ => {
                        if x < w / 2 {
                            0
                        } else {
                            max
                        }
                    }
                } as u16;
                words[p][y * stride + x] = value
                    << if c.msb_aligned && c.bit_depth > 8 {
                        16 - c.bit_depth
                    } else {
                        0
                    };
                bytes[p][y * stride + x] = value as u8;
            }
        }
        raw[p] = if c.bit_depth <= 8 {
            bytes[p].clone()
        } else {
            words[p].iter().flat_map(|x| x.to_ne_bytes()).collect()
        };
    }
    (words, bytes, raw, strides)
}
fn rust_decode(
    stream: &[u8],
    proxy: ProxyMode,
    msb: bool,
    pad: usize,
    threads: usize,
) -> Result<[Vec<u8>; 4], Error> {
    let mut d = Decoder::new(
        stream,
        DecoderConfig {
            proxy,
            msb_aligned: msb,
            threads,
        },
    )?;
    let l = d.layout();
    if l.bit_depth <= 8 {
        let mut p: [Vec<u8>; 4] = core::array::from_fn(|c| {
            vec![0xa5; (l.planes[c].width as usize + pad) * l.planes[c].height as usize]
        });
        let strides = l.planes.map(|p| p.width as usize + pad);
        let views = p.each_mut().map(|v| v.as_mut_slice());
        let [a, b, c, e] = views;
        d.decode(
            stream,
            PlanesMut::U8([
                (a, strides[0]),
                (b, strides[1]),
                (c, strides[2]),
                (e, strides[3]),
            ]),
        )?;
        Ok(p)
    } else {
        let mut p: [Vec<u16>; 4] = core::array::from_fn(|c| {
            vec![0xa5a5; (l.planes[c].width as usize + pad) * l.planes[c].height as usize]
        });
        let strides = l.planes.map(|p| p.width as usize + pad);
        let [a, b, c, e] = p.each_mut().map(|v| v.as_mut_slice());
        d.decode(
            stream,
            PlanesMut::U16([
                (a, strides[0]),
                (b, strides[1]),
                (c, strides[2]),
                (e, strides[3]),
            ]),
        )?;
        Ok(p.map(|p| p.iter().flat_map(|x| x.to_ne_bytes()).collect()))
    }
}
fn error_code(e: Error) -> u32 {
    match e {
        Error::BadParameter => 0x80001005,
        Error::ImpossibleCompression => 0x80001001,
        Error::EncodeFrame => 0x80002035,
        Error::OutOfMemory => 0x80001000,
        _ => 0x80003001,
    }
}
fn run(cell: &Cell) -> Result<bool, String> {
    let c = &cell.cfg;
    let (words, bytes, raw, strides) = input(cell);
    let expected = zenjpegxs_cref::encode(&c_config(c, false, 1), &raw, strides.map(|v| v as u32));
    let mut enc = match Encoder::new(c.clone()) {
        Ok(e) => e,
        Err(e) => {
            return if expected.as_ref().err().copied().map(|v| v as u32) == Some(error_code(e)) {
                Ok(false)
            } else {
                Err(format!("Rust init {e}, C accepted"))
            };
        }
    };
    let src = if c.bit_depth <= 8 {
        PlanesRef::U8(core::array::from_fn(|p| (bytes[p].as_slice(), strides[p])))
    } else {
        PlanesRef::U16(core::array::from_fn(|p| (words[p].as_slice(), strides[p])))
    };
    let actual = enc.encode(src);
    let (actual, expected) = match (actual, expected) {
        (Err(a), Err(b)) if error_code(a) == b as u32 => return Ok(false),
        (Err(a), Err(b)) => return Err(format!("error disagreement Rust {a} C {b:x}")),
        (Err(e), Ok(_)) => return Err(format!("Rust encode {e}, C accepted")),
        (Ok(_), Err(e)) => return Err(format!("C encode error {e:x}, Rust accepted")),
        (Ok(a), Ok(b)) => (a, b),
    };
    if actual.data != expected {
        let i = actual
            .data
            .iter()
            .zip(&expected)
            .position(|(a, b)| a != b)
            .unwrap_or(actual.data.len().min(expected.len()));
        return Err(format!(
            "encoder first byte {i}, Rust len {} C len {}, Rust {:?} C {:?}",
            actual.data.len(),
            expected.len(),
            actual.data.get(i),
            expected.get(i)
        ));
    }
    // Reuse the encoder for different content, then return to the original frame.
    // This exercises persistent DWT scratch and RCT frame tags across frame boundaries.
    let mut varied = cell.clone();
    varied.content = (cell.content + 1) % 4;
    let (vwords, vbytes, vraw, vstrides) = input(&varied);
    let vsrc = if c.bit_depth <= 8 {
        PlanesRef::U8(core::array::from_fn(|p| {
            (vbytes[p].as_slice(), vstrides[p])
        }))
    } else {
        PlanesRef::U16(core::array::from_fn(|p| {
            (vwords[p].as_slice(), vstrides[p])
        }))
    };
    let vexpected =
        zenjpegxs_cref::encode(&c_config(c, false, 1), &vraw, vstrides.map(|v| v as u32))
            .map_err(|e| format!("C reused-frame fixture {e:x}"))?;
    if enc
        .encode(vsrc)
        .map_err(|e| format!("Rust reused-frame encode {e}"))?
        .data
        != vexpected
    {
        return Err("encoder persistent state disagrees on changed frame".into());
    }
    if enc
        .encode(src)
        .map_err(|e| format!("Rust repeated-frame encode {e}"))?
        .data
        != expected
    {
        return Err("encoder persistent state disagrees on repeated frame".into());
    }
    for threads in [1, 4] {
        let mut config = c.clone();
        config.threads = threads;
        let stream = Encoder::new(config)
            .map_err(|e| format!("Rust threads init {e}"))?
            .encode(src)
            .map_err(|e| format!("Rust threads encode {e}"))?;
        if stream.data != expected {
            return Err(format!("Rust thread-count disagreement threads={threads}"));
        }
    }
    let all = zenjpegxs_cref::encode(&c_config(c, true, 8), &raw, strides.map(|v| v as u32))
        .map_err(|e| format!("C ALL encode {e:x}"))?;
    if all != expected {
        return Err("C CPU/thread disagreement".into());
    }
    for (proxy, proxy_id) in [
        (ProxyMode::Full, 0),
        (ProxyMode::Half, 1),
        (ProxyMode::Quarter, 2),
    ] {
        if proxy_id > c.decom_v as u32
            || (c.format == ColourFormat::Yuv420 && proxy_id > c.decom_v.saturating_sub(1) as u32)
        {
            continue;
        }
        for msb in [false, true] {
            let c_pixels =
                zenjpegxs_cref::decode(&expected, 1, false, proxy_id, msb, cell.pad as u32)
                    .map_err(|e| format!("C decode {e:x}"))?;
            let all_pixels =
                zenjpegxs_cref::decode(&actual.data, 8, true, proxy_id, msb, cell.pad as u32)
                    .map_err(|e| format!("C ALL read Rust {e:x}"))?;
            if all_pixels.planes != c_pixels.planes {
                return Err(format!(
                    "C decoder CPU/thread disagreement proxy={proxy_id} msb={msb}"
                ));
            }
            let ours = std::panic::catch_unwind(|| rust_decode(&expected, proxy, msb, cell.pad, 1))
                .map_err(|_| format!("Rust decoder panic proxy={proxy_id} msb={msb}"))?
                .map_err(|e| format!("Rust decode {e} proxy={proxy_id} msb={msb}"))?;
            let threaded = rust_decode(&expected, proxy, msb, cell.pad, 4)
                .map_err(|e| format!("Rust threaded decode {e}"))?;
            if threaded != ours {
                return Err(format!(
                    "Rust decoder thread disagreement proxy={proxy_id} msb={msb}"
                ));
            }
            for (p, plane) in ours.iter().enumerate().take(c_pixels.count) {
                if *plane != c_pixels.planes[p] {
                    let i = plane
                        .iter()
                        .zip(&c_pixels.planes[p])
                        .position(|(a, b)| a != b)
                        .unwrap_or(plane.len().min(c_pixels.planes[p].len()));
                    return Err(format!(
                        "decoder proxy={proxy_id} msb={msb} plane={p} first byte={i} Rust {:?} C {:?}",
                        plane.get(i),
                        c_pixels.planes[p].get(i)
                    ));
                }
            }
        }
    }
    Ok(true)
}
fn preserve_write(path: impl AsRef<std::path::Path>, bytes: impl AsRef<[u8]>) {
    let path = path.as_ref();
    let bytes = bytes.as_ref();
    if path.exists() {
        let previous = std::fs::read(path).unwrap();
        if previous == bytes {
            return;
        }
        let mut backup = path.as_os_str().to_os_string();
        backup.push(format!(
            ".bak-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::rename(path, backup).unwrap();
    }
    std::fs::write(path, bytes).unwrap();
}
fn export(cell: &Cell, root: &std::path::Path) -> Result<(), String> {
    let c = &cell.cfg;
    let (_, _, raw, strides) = input(cell);
    let config = c_config(c, false, 1);
    let stream = zenjpegxs_cref::encode(&config, &raw, strides.map(|v| v as u32))
        .map_err(|e| format!("C fixture encode {e:x}"))?;
    let dir = root.join(&cell.name);
    std::fs::create_dir_all(&dir).unwrap();
    preserve_write(
        dir.join("config.txt"),
        config
            .iter()
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .join(" "),
    );
    preserve_write(
        dir.join("strides.txt"),
        strides
            .iter()
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .join(" "),
    );
    preserve_write(dir.join("stream.jxs"), &stream);
    for (p, plane) in raw.iter().enumerate() {
        preserve_write(dir.join(format!("input{p}.raw")), plane);
    }
    for (proxy, id) in [
        (ProxyMode::Full, 0),
        (ProxyMode::Half, 1),
        (ProxyMode::Quarter, 2),
    ] {
        let _ = proxy;
        if id > c.decom_v as u32
            || (c.format == ColourFormat::Yuv420 && id > c.decom_v.saturating_sub(1) as u32)
        {
            continue;
        }
        for msb in [false, true] {
            let image = zenjpegxs_cref::decode(&stream, 1, false, id, msb, cell.pad as u32)
                .map_err(|e| format!("C fixture decode {e:x}"))?;
            for p in 0..image.count {
                preserve_write(
                    dir.join(format!("pixels-{id}-{}-{p}.raw", msb as u8)),
                    &image.planes[p],
                );
            }
        }
    }
    Ok(())
}
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let suite = args.first().map(String::as_str).unwrap_or("smoke");
    let list = args.get(1).is_some_and(|v| v == "--list");
    let filter = if list {
        ""
    } else {
        args.get(1).map(String::as_str).unwrap_or("")
    };
    let cells: Vec<_> = cells(suite)
        .into_iter()
        .filter(|c| {
            if let Some(prefix) = filter.strip_prefix('^') {
                c.name.starts_with(prefix)
            } else if let Some(exact) = filter.strip_prefix('=') {
                c.name == exact
            } else {
                c.name.contains(filter)
            }
        })
        .collect();
    assert!(!cells.is_empty(), "no cells selected");
    if list {
        for cell in &cells {
            println!("{}", cell.name);
        }
        return;
    }
    if let Some(root) = std::env::var_os("XS_EXPORT_FIXTURES") {
        for cell in &cells {
            export(cell, std::path::Path::new(&root)).unwrap();
        }
        println!("Exported {} real-C fixture cells", cells.len());
        return;
    }
    let mut passed = 0;
    let mut rejected = 0;
    let total = cells.len();
    for cell in cells {
        let name = cell.name.clone();
        match std::panic::catch_unwind(|| run(&cell)) {
            Ok(Ok(true)) => {
                passed += 1;
                println!("PASS {name}");
            }
            Ok(Ok(false)) => {
                rejected += 1;
                println!("REJECT-AGREE {name}");
            }
            Ok(Err(e)) => println!("FAIL {name}: {e}"),
            Err(_) => println!("FAIL {name}: Rust panic"),
        }
    }
    println!(
        "identity cells {passed}/{} passed; agreeing rejections {rejected}/{total} selected configurations (identity includes encoder bytes, C tiers/threads, decoder pixels, strided padding)",
        total - rejected
    );
    if passed + rejected != total {
        std::process::exit(1);
    }
}
