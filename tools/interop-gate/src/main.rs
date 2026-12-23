//! Unpublished independent-codec assessment. Disagreements are retained, never skipped.
#![forbid(unsafe_code)]
use jpeg_xs::raw::*;
use jpeg_xs::*;
use oxideav_jpegxs::{Components, EncodeOptions, Plane};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
#[path = "../../../rust/crates/zenjpegxs/src/oracle_config.rs"]
mod oracle_config;
type Res<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Pixels {
    width: u32,
    height: u32,
    depths: Vec<u8>,
    widths: Vec<usize>,
    heights: Vec<usize>,
    planes: Vec<Vec<u8>>,
}
fn oxide(stream: &[u8]) -> Res<Pixels> {
    let c = oxideav_jpegxs::decode_components(stream).map_err(|e| e.to_string())?;
    let widths: Vec<_> = c
        .sampling
        .iter()
        .map(|&(sx, _)| c.width.div_ceil(sx.into()) as usize)
        .collect();
    let heights: Vec<_> = c
        .sampling
        .iter()
        .map(|&(_, sy)| c.height.div_ceil(sy.into()) as usize)
        .collect();
    let planes = c
        .planes
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let row = widths[i] * if c.bit_depths[i] <= 8 { 1 } else { 2 };
            (0..heights[i])
                .flat_map(|y| p.data[y * p.stride..y * p.stride + row].iter().copied())
                .collect()
        })
        .collect();
    Ok(Pixels {
        width: c.width,
        height: c.height,
        depths: c.bit_depths,
        widths,
        heights,
        planes,
    })
}
fn svt(stream: &[u8]) -> Res<Pixels> {
    let p = zenjpegxs_cref::decode(stream, 1, false, 0, false, 0)
        .map_err(|e| format!("SVT error {e:#x}"))?;
    Ok(Pixels {
        width: p.width,
        height: p.height,
        depths: vec![p.depth; p.count],
        widths: p.widths[..p.count].iter().map(|&n| n as usize).collect(),
        heights: p.heights[..p.count].iter().map(|&n| n as usize).collect(),
        planes: p.planes.into_iter().take(p.count).collect(),
    })
}
fn zen(stream: &[u8], threads: usize) -> Res<Pixels> {
    let mut d = Decoder::new(
        stream,
        DecoderConfig {
            threads,
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())?;
    let l = d.layout();
    let n = l.plane_count as usize;
    let strides = l.planes.map(|p| p.width as usize + 7);
    let mut bytes: [Vec<u8>; 4] =
        core::array::from_fn(|i| vec![0xa5; strides[i] * l.planes[i].height as usize]);
    let mut words: [Vec<u16>; 4] =
        core::array::from_fn(|i| vec![0xa5a5; strides[i] * l.planes[i].height as usize]);
    if l.bit_depth <= 8 {
        let mut i = 0;
        d.decode_raw(
            stream,
            PlanesMut::U8(bytes.each_mut().map(|p| {
                let s = strides[i];
                i += 1;
                (p.as_mut_slice(), s)
            })),
        )
        .map_err(|e| e.to_string())?;
    } else {
        let mut i = 0;
        d.decode_raw(
            stream,
            PlanesMut::U16(words.each_mut().map(|p| {
                let s = strides[i];
                i += 1;
                (p.as_mut_slice(), s)
            })),
        )
        .map_err(|e| e.to_string())?;
    }
    let mut planes = Vec::new();
    for i in 0..n {
        let w = l.planes[i].width as usize;
        let h = l.planes[i].height as usize;
        let mut p = Vec::new();
        for y in 0..h {
            for x in 0..w {
                if l.bit_depth <= 8 {
                    p.push(bytes[i][y * strides[i] + x]);
                } else {
                    p.extend(words[i][y * strides[i] + x].to_le_bytes());
                }
            }
            if l.bit_depth <= 8 {
                assert!(
                    bytes[i][y * strides[i] + w..(y + 1) * strides[i]]
                        .iter()
                        .all(|&v| v == 0xa5)
                );
            } else {
                assert!(
                    words[i][y * strides[i] + w..(y + 1) * strides[i]]
                        .iter()
                        .all(|&v| v == 0xa5a5)
                );
            }
        }
        planes.push(p);
    }
    Ok(Pixels {
        width: l.width,
        height: l.height,
        depths: vec![l.bit_depth; n],
        widths: l.planes[..n].iter().map(|p| p.width as usize).collect(),
        heights: l.planes[..n].iter().map(|p| p.height as usize).collect(),
        planes,
    })
}
fn checked(f: impl FnOnce() -> Res<Pixels> + std::panic::UnwindSafe) -> Res<Pixels> {
    std::panic::catch_unwind(f).unwrap_or_else(|_| Err("PANIC".into()))
}
fn compare(a: &Res<Pixels>, b: &Res<Pixels>) -> Value {
    match (a, b) {
        (Ok(a), Ok(b)) if a == b => json!({"status":"exact"}),
        (Ok(a), Ok(b)) => {
            let first = a
                .planes
                .iter()
                .zip(&b.planes)
                .enumerate()
                .find_map(|(p, (a, b))| {
                    a.iter()
                        .zip(b)
                        .position(|(a, b)| a != b)
                        .map(|i| json!({"plane":p,"byte":i,"left":a[i],"right":b[i]}))
                });
            json!({"status":"different","first":first,"left_geometry":[a.width,a.height,&a.widths,&a.heights],"right_geometry":[b.width,b.height,&b.widths,&b.heights]})
        }
        (Err(a), Err(b)) => json!({"status":"both_reject","left":a,"right":b}),
        (Err(a), _) => json!({"status":"left_reject","error":a}),
        (_, Err(b)) => json!({"status":"right_reject","error":b}),
    }
}
fn summary(p: &Res<Pixels>) -> Value {
    match p {
        Ok(p) => {
            json!({"status":"decoded","width":p.width,"height":p.height,"depths":p.depths,"plane_bytes":p.planes.iter().map(Vec::len).collect::<Vec<_>>()})
        }
        Err(e) => json!({"status":"rejected","error":e}),
    }
}
fn assess(out: &Path, id: &str, producer: &str, stream: &[u8], original: Option<&Pixels>) -> Value {
    fs::write(out.join(format!("{id}.jxs")), stream).unwrap();
    let a = checked(|| zen(stream, 1));
    let a4 = checked(|| zen(stream, 4));
    let b = checked(|| svt(stream));
    let c = checked(|| oxide(stream));
    let t = std::panic::catch_unwind(|| ticoraw::decode_ticoraw(stream))
        .map(|p| p.map_err(|e| e.to_string()))
        .unwrap_or_else(|_| Err("PANIC".into()));
    for (name, p) in [("zen", &a), ("svt", &b), ("oxideav", &c)] {
        if let Ok(p) = p {
            for (i, bytes) in p.planes.iter().enumerate() {
                fs::write(out.join(format!("{id}.{name}.p{i}")), bytes).unwrap();
            }
        }
    }
    let unrestricted = if producer == "zenjpegxs+SVT-byte-control" {
        let mut diagnostic = stream.to_vec();
        let mut at = 2;
        loop {
            let marker = u16::from_be_bytes(diagnostic[at..at + 2].try_into().unwrap());
            let len = u16::from_be_bytes(diagnostic[at + 2..at + 4].try_into().unwrap()) as usize;
            if marker == 0xff12 {
                diagnostic[at + 8..at + 12].fill(0);
                break;
            }
            at += 2 + len;
        }
        fs::write(
            out.join(format!("{id}.unrestricted-diagnostic.jxs")),
            &diagnostic,
        )
        .unwrap();
        let z = checked(|| zen(&diagnostic, 1));
        let s = checked(|| svt(&diagnostic));
        let o = checked(|| oxide(&diagnostic));
        Some(
            json!({"change":"Ppih and Plev cleared; payload unchanged; not original-stream interoperability", "oxideav":summary(&o),"zen_oxideav":compare(&z,&o),"svt_oxideav":compare(&s,&o),"zen_original_pixels":compare(&a,&z)}),
        )
    } else {
        None
    };
    json!({"id":id,"producer":producer,"stream_bytes":stream.len(),"zen":summary(&a),"svt":summary(&b),"oxideav":summary(&c),
        "zen_svt":compare(&a,&b),"zen_oxideav":compare(&a,&c),"svt_oxideav":compare(&b,&c),"zen_threads":compare(&a,&a4),
        "lossless_source":original.map(|p|json!({"zen":compare(&Ok(p.clone()),&a),"svt":compare(&Ok(p.clone()),&b),"oxideav":compare(&Ok(p.clone()),&c)})),
        "unrestricted_diagnostic":unrestricted,
        "ticoraw":match t {Ok(p)=>json!({"status":"decoded","width":p.width,"height":p.height}),Err(e)=>json!({"status":"rejected","error":e})}})
}
fn components(
    width: u32,
    height: u32,
    depth: u8,
    sampling: Vec<(u8, u8)>,
    cpih: u8,
    seed: u32,
) -> Components {
    let mut state = seed;
    let planes = sampling
        .iter()
        .enumerate()
        .map(|(i, &(sx, sy))| {
            let w = width.div_ceil(sx.into()) as usize;
            let h = height.div_ceil(sy.into()) as usize;
            let mut data = Vec::new();
            for y in 0..h {
                for x in 0..w {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    let value = ((state as usize ^ (x * 7919 + y * 1237 + i * 997))
                        & ((1usize << depth) - 1)) as u16;
                    if depth == 8 {
                        data.push(value as u8);
                    } else {
                        data.extend(value.to_le_bytes());
                    }
                }
            }
            Plane::new(w * if depth == 8 { 1 } else { 2 }, data)
        })
        .collect();
    Components::new(
        width,
        height,
        cpih,
        vec![depth; sampling.len()],
        sampling,
        planes,
    )
    .unwrap()
}
fn pixels(c: &Components) -> Pixels {
    Pixels {
        width: c.width,
        height: c.height,
        depths: c.bit_depths.clone(),
        widths: c
            .sampling
            .iter()
            .map(|&(sx, _)| c.width.div_ceil(sx.into()) as usize)
            .collect(),
        heights: c
            .sampling
            .iter()
            .map(|&(_, sy)| c.height.div_ceil(sy.into()) as usize)
            .collect(),
        planes: c.planes.iter().map(|p| p.data.clone()).collect(),
    }
}
fn zen_encode(c: &Components, format: ColourFormat, lossless: bool, v: u8) -> Res<Vec<u8>> {
    zen_encode_declared(c, format, lossless, v, None)
}
fn zen_encode_declared(
    c: &Components,
    format: ColourFormat,
    lossless: bool,
    v: u8,
    declaration: Option<(u16, u16)>,
) -> Res<Vec<u8>> {
    let mut config = EncoderSessionConfig {
        width: c.width,
        height: c.height,
        bit_depth: c.bit_depths[0],
        format,
        lossless,
        color_transform: c.cpih == 1,
        decom_v: v,
        decom_h: 5,
        slice_height: 16,
        bpp_numerator: 8,
        threads: 1,
        ..Default::default()
    };
    if let Some((profile, level)) = declaration {
        config.profile_override = profile;
        config.level_override = level;
    }
    let mut e = EncoderSession::new(config.clone()).map_err(|e| e.to_string())?;
    let mut b: [Vec<u8>; 4] =
        core::array::from_fn(|i| c.planes.get(i).map_or(Vec::new(), |p| p.data.clone()));
    let strides = core::array::from_fn(|i| {
        c.sampling
            .get(i)
            .map_or(0, |&(sx, _)| c.width.div_ceil(sx.into()) as usize)
    });
    // Include real row padding, preserving active source samples.
    for (i, plane) in b.iter_mut().enumerate().take(c.planes.len()) {
        let row = c.planes[i].stride;
        let mut p = Vec::new();
        for r in plane.chunks(row) {
            p.extend(r);
            p.extend(vec![0xa5; 7 * if config.bit_depth <= 8 { 1 } else { 2 }]);
        }
        *plane = p;
    }
    let padded = strides.map(|s| s + 7);
    let frame = if config.bit_depth <= 8 {
        e.encode(PlanesRef::U8(core::array::from_fn(|i| {
            (b[i].as_slice(), padded[i])
        })))
    } else {
        let w: [Vec<u16>; 4] = core::array::from_fn(|i| {
            b[i].as_chunks::<2>()
                .0
                .iter()
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect()
        });
        e.encode(PlanesRef::U16(core::array::from_fn(|i| {
            (w[i].as_slice(), padded[i])
        })))
    }
    .map_err(|e| e.to_string())?;
    let cb = zenjpegxs_cref::encode(
        &oracle_config::c_config(&config, false, 1),
        &b,
        padded.map(|s| s as u32),
    )
    .map_err(|e| format!("SVT encode {e:#x}"))?;
    if frame.data != cb {
        return Err("ZEN_SVT_ENCODER_BYTES_DIFFER".into());
    }
    Ok(frame.data)
}
fn matrix(out: &Path) {
    use std::io::Write;
    fs::create_dir(out).unwrap();
    let mut report = fs::File::create(out.join("cases.jsonl")).unwrap();
    let mut emit = |row: Value| {
        writeln!(report, "{row}").unwrap();
        report.flush().unwrap();
        println!("{}", row["id"]);
    };
    let formats = [
        ("444", ColourFormat::Yuv444, vec![(1, 1); 3], 0),
        ("422", ColourFormat::Yuv422, vec![(1, 1), (2, 1), (2, 1)], 0),
        ("420", ColourFormat::Yuv420, vec![(1, 1), (2, 2), (2, 2)], 0),
        ("rgb-rct", ColourFormat::Rgb, vec![(1, 1); 3], 1),
        ("four", ColourFormat::FourComponents, vec![(1, 1); 4], 0),
        (
            "422a",
            ColourFormat::Yuv422Alpha,
            vec![(1, 1), (2, 1), (2, 1), (1, 1)],
            0,
        ),
    ];
    for (name, format, sampling, cpih) in formats {
        for depth in [8, 10, 12, 14] {
            for v in 0..=2 {
                if name == "420" && v == 0 {
                    continue;
                }
                let c = components(128, 48, depth, sampling.clone(), cpih, 0x893ad123);
                for lossless in [false, true] {
                    let id = format!(
                        "zen-{name}-d{depth}-v{v}-{}",
                        if lossless { "lossless" } else { "cbr" }
                    );
                    match zen_encode(&c, format, lossless, v) {
                        Ok(s) => emit(assess(
                            out,
                            &id,
                            "zenjpegxs+SVT-byte-control",
                            &s,
                            lossless.then(|| pixels(&c)).as_ref(),
                        )),
                        Err(e) => emit(json!({"id":id,"producer":"zenjpegxs","encode_error":e})),
                    }
                }
                for mode in ["lossless", "lossy", "highprec"] {
                    let id = format!("oxide-{name}-d{depth}-v{v}-{mode}");
                    let mut opts = EncodeOptions::default();
                    opts.levels_x = Some(5);
                    opts.levels_y = Some(v);
                    opts.slice_height = Some(16 >> v);
                    opts.quantization = if mode == "lossless" { 0 } else { 3 };
                    opts.high_precision = mode == "highprec";
                    opts.sign_packet = true;
                    match std::panic::catch_unwind(|| oxideav_jpegxs::encode_components(&c, &opts))
                    {
                        Ok(Ok(s)) => emit(assess(
                            out,
                            &id,
                            "oxideav-jpegxs",
                            &s,
                            (mode == "lossless").then(|| pixels(&c)).as_ref(),
                        )),
                        other => emit(
                            json!({"id":id,"producer":"oxideav-jpegxs","encode_error":format!("{other:?}")}),
                        ),
                    }
                }
            }
        }
    }
    for (name, n, depth, cpih, sd, width, height) in [
        ("gray8", 1, 8, 0, 0, 128, 48),
        ("gray16", 1, 16, 0, 0, 128, 48),
        ("two", 2, 8, 0, 0, 128, 48),
        ("five", 5, 8, 0, 0, 128, 48),
        ("eight", 8, 8, 0, 0, 128, 48),
        ("four16", 4, 16, 0, 0, 128, 48),
        ("star", 4, 12, 3, 0, 128, 48),
        ("star-sd1", 4, 12, 3, 1, 128, 48),
        ("odd444", 3, 8, 0, 0, 65, 33),
    ] {
        let c = components(width, height, depth, vec![(1, 1); n], cpih, 0x38389a1);
        let mut opts = EncodeOptions::default();
        opts.levels_x = Some(5);
        opts.levels_y = Some(2);
        opts.slice_height = Some(4);
        opts.suppressed_components = sd;
        let id = format!("oxide-scope-{name}");
        match std::panic::catch_unwind(|| oxideav_jpegxs::encode_components(&c, &opts)) {
            Ok(Ok(s)) => emit(assess(out, &id, "oxideav-jpegxs", &s, Some(&pixels(&c)))),
            other => emit(
                json!({"id":id,"producer":"oxideav-jpegxs","encode_error":format!("{other:?}")}),
            ),
        }
    }
}
fn camera(path: &Path, out: &Path) {
    let path = codec_corpus::Corpus::new()
        .unwrap()
        .local_path(path.parent().unwrap())
        .unwrap()
        .join(path.file_name().unwrap());
    fs::create_dir(out).unwrap();
    let nef = fs::read(path).unwrap();
    let container = ticoraw::container::parse_nef(&nef).unwrap();
    let decoded = ticoraw::decode_nef(&nef).unwrap();
    let bare = ticoraw::decode_ticoraw(container.strip).unwrap();
    assert_eq!(decoded.image.pixels, bare.pixels);
    let mut row = assess(out, "camera-strip", "camera", container.strip, None);
    let bytes: Vec<u8> = bare.pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
    fs::write(out.join("camera.ticoraw.cfa-u16le"), bytes).unwrap();
    row["ticoraw"] =
        json!({"status":"decoded","width":bare.width,"height":bare.height,"nef_equals_bare":true});
    row["header"] = json!({"pih":format!("{:?}",ticoraw::header::parse_main_header(container.strip).unwrap().pih)});
    fs::write(out.join("camera.json"), format!("{row}\n")).unwrap();
    println!("{row}");
}
fn declared_profiles(out: &Path) {
    use std::io::Write;
    fs::create_dir(out).unwrap();
    let mut log = fs::File::create(out.join("cases.jsonl")).unwrap();
    let mut count = 0;
    for (name, format, sampling, cpih) in [
        ("444", ColourFormat::Yuv444, vec![(1, 1); 3], 0),
        ("422", ColourFormat::Yuv422, vec![(1, 1), (2, 1), (2, 1)], 0),
        ("rgb-rct", ColourFormat::Rgb, vec![(1, 1); 3], 1),
        ("four", ColourFormat::FourComponents, vec![(1, 1); 4], 0),
        (
            "422a",
            ColourFormat::Yuv422Alpha,
            vec![(1, 1), (2, 1), (2, 1), (1, 1)],
            0,
        ),
    ] {
        for depth in [8, 10, 12] {
            for v in 0..=2 {
                let c = components(128, 48, depth, sampling.clone(), cpih, 0x893ad123);
                let profile = match (v == 2, c.planes.len() == 4) {
                    (true, true) => 0x4e40,
                    (true, false) => 0x4a40,
                    (false, true) => 0x3e40,
                    (false, false) => 0x3a40,
                };
                // 2k-1, 9bpp bounds this 128x48, 8bpp control and is included in
                // the peer's older profile/level table.
                let stream =
                    zen_encode_declared(&c, format, false, v, Some((profile, 0x100c))).unwrap();
                let id = format!("declared-{name}-d{depth}-v{v}");
                let row = assess(out, &id, "zenjpegxs+SVT-byte-control", &stream, None);
                writeln!(log, "{row}").unwrap();
                log.flush().unwrap();
                for key in ["zen_svt", "zen_threads", "zen_oxideav"] {
                    assert_eq!(row[key]["status"], "exact", "{id} {key}: {row}");
                }
                count += 1;
            }
        }
    }
    assert_eq!(count, 45);
    println!("45/45 explicitly declared controls match unmodified published decoders");
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    match args[1].as_str() {
        "matrix" => matrix(Path::new(&args[2])),
        "declared-profiles" => declared_profiles(Path::new(&args[2])),
        "camera" => camera(Path::new(&args[2]), Path::new(&args[3])),
        _ => panic!("matrix OUTPUT | camera INPUT OUTPUT"),
    }
}
