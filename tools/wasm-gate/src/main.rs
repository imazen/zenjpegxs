//! Standalone runtime differential gate using externally generated real-C fixtures.
use std::{fs, path::Path};
use zenjpegxs::*;
fn numbers(path: &Path) -> Vec<u32> {
    fs::read_to_string(path)
        .unwrap()
        .split_whitespace()
        .map(|x| x.parse().unwrap())
        .collect()
}
fn config(v: &[u32]) -> EncoderConfig {
    EncoderConfig {
        width: v[0],
        height: v[1],
        bit_depth: v[2] as u8,
        format: match v[3] {
            2 => ColourFormat::Yuv420,
            3 => ColourFormat::Yuv422,
            4 => ColourFormat::Yuv444,
            5 => ColourFormat::FourComponents,
            7 => ColourFormat::Yuv422Alpha,
            8 => ColourFormat::Rgb,
            9 => ColourFormat::Rgba,
            21 => ColourFormat::PackedYuv444OrRgb,
            _ => panic!("format"),
        },
        bpp_numerator: v[4],
        bpp_denominator: v[5],
        decom_v: v[6] as u8,
        decom_h: v[7] as u8,
        slice_height: v[8],
        quantization: if v[9] == 0 {
            QuantType::Deadzone
        } else {
            QuantType::Uniform
        },
        rate_control: match v[10] {
            0 => RateControl::PerPrecinct,
            1 => RateControl::PerPrecinctMovePadding,
            2 => RateControl::PerSlice,
            _ => RateControl::PerSliceMaxRate,
        },
        signs: match v[11] {
            0 => SignHandling::Off,
            1 => SignHandling::Fast,
            _ => SignHandling::Full,
        },
        significance: v[12] != 0,
        vertical_prediction: match v[13] {
            0 => VerticalPrediction::Disabled,
            1 => VerticalPrediction::ZeroResidual,
            _ => VerticalPrediction::ZeroCoefficients,
        },
        raw_mode_disabled: v[14] != 0,
        cap_compat: v[15] != 0,
        lossless: v[16] != 0,
        msb_aligned: v[17] != 0,
        color_transform: v[18] != 0,
        cpu_profile: if v[19] == 0 {
            CpuProfile::LowLatency
        } else {
            CpuProfile::LowCpu
        },
        threads: 1,
        slice_packetization: v[21] != 0,
        profile_override: v[22] as u16,
        level_override: v[23] as u16,
    }
}
fn run(dir: &Path) -> Result<(), String> {
    let v = numbers(&dir.join("config.txt"));
    let cfg = config(&v);
    let strides = numbers(&dir.join("strides.txt"));
    let raw: [Vec<u8>; 4] =
        core::array::from_fn(|c| fs::read(dir.join(format!("input{c}.raw"))).unwrap());
    let words: [Vec<u16>; 4] = core::array::from_fn(|c| {
        raw[c]
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect()
    });
    let expected = fs::read(dir.join("stream.jxs")).unwrap();
    let mut encoder = Encoder::new(cfg.clone()).map_err(|e| e.to_string())?;
    let input = if cfg.bit_depth <= 8 {
        PlanesRef::U8(core::array::from_fn(|c| (&raw[c][..], strides[c] as usize)))
    } else {
        PlanesRef::U16(core::array::from_fn(|c| {
            (&words[c][..], strides[c] as usize)
        }))
    };
    let actual = encoder.encode(input).map_err(|e| e.to_string())?;
    if actual.data != expected {
        return Err("encoder bytes".into());
    }
    for (proxy, id) in [
        (ProxyMode::Full, 0),
        (ProxyMode::Half, 1),
        (ProxyMode::Quarter, 2),
    ] {
        if id > cfg.decom_v as u32
            || (cfg.format == ColourFormat::Yuv420 && id > cfg.decom_v.saturating_sub(1) as u32)
        {
            continue;
        }
        for msb in [false, true] {
            let mut decoder = Decoder::new(
                &expected,
                DecoderConfig {
                    proxy,
                    msb_aligned: msb,
                    threads: 1,
                },
            )
            .map_err(|e| e.to_string())?;
            let l = decoder.layout();
            let s = l.planes.map(|p| p.width as usize + 7);
            let actual = if cfg.bit_depth <= 8 {
                let mut p: [Vec<u8>; 4] =
                    core::array::from_fn(|c| vec![0xa5; s[c] * l.planes[c].height as usize]);
                let [a, b, c, d] = p.each_mut().map(|p| p.as_mut_slice());
                decoder
                    .decode(
                        &expected,
                        PlanesMut::U8([(a, s[0]), (b, s[1]), (c, s[2]), (d, s[3])]),
                    )
                    .map_err(|e| e.to_string())?;
                p
            } else {
                let mut p: [Vec<u16>; 4] =
                    core::array::from_fn(|c| vec![0xa5a5; s[c] * l.planes[c].height as usize]);
                let [a, b, c, d] = p.each_mut().map(|p| p.as_mut_slice());
                decoder
                    .decode(
                        &expected,
                        PlanesMut::U16([(a, s[0]), (b, s[1]), (c, s[2]), (d, s[3])]),
                    )
                    .map_err(|e| e.to_string())?;
                p.map(|p| p.iter().flat_map(|v| v.to_le_bytes()).collect())
            };
            for c in 0..l.plane_count as usize {
                let pixels =
                    fs::read(dir.join(format!("pixels-{id}-{}-{c}.raw", msb as u8))).unwrap();
                if actual[c] != pixels {
                    return Err(format!("decoder pixels proxy={id} msb={msb} plane={c}"));
                }
            }
        }
    }
    Ok(())
}
fn main() {
    let root = std::env::args().nth(1).expect("fixture directory");
    let mut dirs: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    dirs.sort();
    assert!(!dirs.is_empty());
    let total = dirs.len();
    let mut passed = 0;
    for dir in dirs {
        match run(&dir) {
            Ok(()) => {
                passed += 1;
                println!("PASS {}", dir.file_name().unwrap().to_string_lossy());
            }
            Err(e) => println!("FAIL {}: {e}", dir.display()),
        }
    }
    println!("Frame identity {passed}/{total}");
    if passed != total {
        std::process::exit(1);
    }
}
