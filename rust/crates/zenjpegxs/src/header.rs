//! Codestream marker parsing and writing. Ports `ParseHeader.c` and `PackHeaders.c`.

use crate::error::{Error, Result};
use crate::pi::{MAX_BANDS, MAX_COMPONENTS};
use crate::reader::BitReader;
use crate::types::{ColourFormat, ImageLayout, PlaneLayout, ProxyMode};

pub(crate) const SOC: u16 = 0xff10;
pub(crate) const EOC: u16 = 0xff11;
pub(crate) const PIH: u16 = 0xff12;
pub(crate) const CDT: u16 = 0xff13;
pub(crate) const WGT: u16 = 0xff14;
pub(crate) const COM: u16 = 0xff15;
pub(crate) const NLT: u16 = 0xff16;
pub(crate) const CWD: u16 = 0xff17;
pub(crate) const CTS: u16 = 0xff18;
pub(crate) const CRG: u16 = 0xff19;
pub(crate) const SLH: u16 = 0xff20;
pub(crate) const CAP: u16 = 0xff50;

pub(crate) const PICTURE_HEADER_SIZE: u32 = 26;
pub(crate) const SLICE_HEADER_SIZE: u32 = 6;
pub(crate) const PRECINCT_HEADER_SIZE: u32 = 5;
pub(crate) const PACKET_HEADER_LONG_SIZE: u32 = 7;
pub(crate) const PACKET_HEADER_SHORT_SIZE: u32 = 5;
pub(crate) const PRECINCT_MAX_BYTES: u32 = 1_048_575;
const MAX_CAPABILITY: u32 = 16;
const SPEC_MAX_COMPONENTS: i32 = 8;

/// Fields that must stay the same for every frame a decoder handles.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct HeaderConst {
    pub exist_cap: bool,
    pub exist_pih: bool,
    pub exist_cdt: bool,
    pub exist_wgt: bool,
    pub ppih: u32,
    pub plev: u32,
    pub width: i32,
    pub height: i32,
    pub precinct_width: u32,
    pub hsl: u32,
    pub comps_num: u8,
    pub decom_h: i32,
    pub decom_v: i32,
    pub sd: i32,
    pub cpih: u8,
    pub sx: [u32; MAX_COMPONENTS],
    pub sy: [u32; MAX_COMPONENTS],
    pub bit_depth: [u8; MAX_COMPONENTS],
    pub capability: [u8; MAX_CAPABILITY as usize],
    pub coeff_group_size: i32,
    pub significance_group_size: i32,
    pub gain: [u8; MAX_BANDS],
    pub priority: [u8; MAX_BANDS],
}

impl Default for HeaderConst {
    fn default() -> Self {
        Self {
            exist_cap: false,
            exist_pih: false,
            exist_cdt: false,
            exist_wgt: false,
            ppih: 0,
            plev: 0,
            width: 0,
            height: 0,
            precinct_width: 0,
            hsl: 0,
            comps_num: 0,
            decom_h: 0,
            decom_v: 0,
            sd: 0,
            cpih: 0,
            sx: [0; MAX_COMPONENTS],
            sy: [0; MAX_COMPONENTS],
            bit_depth: [0; MAX_COMPONENTS],
            capability: [0; MAX_CAPABILITY as usize],
            coeff_group_size: 0,
            significance_group_size: 0,
            gain: [0; MAX_BANDS],
            priority: [0; MAX_BANDS],
        }
    }
}

/// Fields that may change per frame.
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct HeaderDynamic {
    pub exist_cts: bool,
    pub exist_crg: bool,
    pub lcod: u32,
    pub bw: u8,
    pub fq: u8,
    pub br: u8,
    pub fslc: u8,
    pub ppoc: u8,
    pub lh: u8,
    pub rl: u8,
    pub qpih: u8,
    pub fs: u8,
    pub rm: u8,
    pub tnlt: u8,
    pub tnlt_sigma: u8,
    pub tnlt_alpha: u16,
    pub tnlt_t1: u32,
    pub tnlt_t2: u32,
    pub tnlt_e: u8,
    pub cf: u8,
    pub cf_e1: u8,
    pub cf_e2: u8,
    pub xcrg: [u16; MAX_COMPONENTS],
    pub ycrg: [u16; MAX_COMPONENTS],
}

fn get_capabilities(r: &mut BitReader<'_>, h: &mut HeaderConst) -> Result<()> {
    if h.exist_cap {
        return crate::error::located(Error::InvalidBitstream);
    }
    h.exist_cap = true;
    if !r.enough_bytes(4) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    if r.u16() != CAP {
        return crate::error::located(Error::InvalidBitstream);
    }
    let size_bytes = r.u16().wrapping_sub(2) as u32;
    if size_bytes * 8 > MAX_CAPABILITY {
        return crate::error::located(Error::InvalidBitstream);
    }
    if !r.enough_bytes(size_bytes) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    for i in 0..size_bytes * 8 {
        h.capability[i as usize] = r.bit();
    }
    r.align();
    Ok(())
}

fn get_picture_header(
    r: &mut BitReader<'_>,
    h: &mut HeaderConst,
    d: &mut HeaderDynamic,
) -> Result<()> {
    if !h.exist_cap || h.exist_pih {
        return crate::error::located(Error::InvalidBitstream);
    }
    h.exist_pih = true;
    if !r.enough_bytes(PICTURE_HEADER_SIZE + 2) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    if r.u16() != PIH {
        return crate::error::located(Error::InvalidBitstream);
    }
    if r.u16() as u32 != PICTURE_HEADER_SIZE {
        return crate::error::located(Error::InvalidBitstream);
    }
    d.lcod = r.u32();
    h.ppih = r.u16() as u32;
    h.plev = r.u16() as u32;
    h.width = r.u16() as i32;
    h.height = r.u16() as i32;
    h.precinct_width = r.u16() as u32;
    h.hsl = r.u16() as u32;
    if h.hsl < 1 {
        return crate::error::located(Error::InvalidBitstream);
    }
    h.comps_num = r.u8();
    if h.comps_num < 1 || h.comps_num as i32 > SPEC_MAX_COMPONENTS {
        return crate::error::located(Error::InvalidBitstream);
    }
    h.coeff_group_size = r.u8() as i32;
    if h.coeff_group_size != 4 {
        return crate::error::located(Error::InvalidBitstream);
    }
    h.significance_group_size = r.u8() as i32;
    if h.significance_group_size != 8 {
        return crate::error::located(Error::InvalidBitstream);
    }
    d.bw = r.u8();
    let [fq, br] = r.fields_2x4();
    d.fq = fq;
    d.br = br;
    if !(d.fq == 0 || (d.bw == 18 && d.fq == 6) || (d.bw == 20 && d.fq == 8)) {
        return crate::error::located(Error::InvalidBitstream);
    }
    if d.br != 4 {
        return crate::error::located(Error::InvalidBitstream);
    }
    let [fslc, ppoc, cpih] = r.fields_134();
    d.fslc = fslc;
    if d.fslc != 0 {
        return crate::error::located(Error::InvalidBitstream);
    }
    d.ppoc = ppoc;
    if d.ppoc != 0 {
        return crate::error::located(Error::InvalidBitstream);
    }
    h.cpih = cpih;
    if h.cpih != 0 && h.cpih != 1 && h.cpih != 3 {
        return crate::error::located(Error::InvalidBitstream);
    }
    let [dh, dv] = r.fields_2x4();
    h.decom_h = dh as i32;
    h.decom_v = dv as i32;
    let v = r.fields_2222();
    d.lh = v[0] >> 1;
    d.rl = v[0] & 1;
    d.qpih = v[1];
    if d.qpih > 1 {
        return crate::error::located(Error::InvalidBitstream);
    }
    d.fs = v[2];
    if d.fs > 1 {
        return crate::error::located(Error::InvalidBitstream);
    }
    d.rm = v[3];
    if d.rm > 1 {
        return crate::error::located(Error::InvalidBitstream);
    }
    Ok(())
}

fn get_component_table(r: &mut BitReader<'_>, h: &mut HeaderConst) -> Result<()> {
    if !h.exist_cap || !h.exist_pih || h.exist_cdt {
        return crate::error::located(Error::InvalidBitstream);
    }
    h.exist_cdt = true;
    if !r.enough_bytes(h.comps_num as u32 * 2 + 2) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    let size_bytes = r.u16().wrapping_sub(2) as u32;
    if size_bytes != 2 * h.comps_num as u32 {
        return crate::error::located(Error::InvalidBitstream);
    }
    if h.comps_num as usize > MAX_COMPONENTS {
        return crate::error::located(Error::InvalidBitstream);
    }
    for c in 0..h.comps_num as usize {
        h.bit_depth[c] = r.u8();
        if h.bit_depth[c] < 8 || h.bit_depth[c] > 16 {
            return crate::error::located(Error::InvalidBitstream);
        }
        let [sx, sy] = r.fields_2x4();
        h.sx[c] = sx as u32;
        h.sy[c] = sy as u32;
    }
    Ok(())
}

fn get_weights_table(r: &mut BitReader<'_>, h: &mut HeaderConst) -> Result<()> {
    if !h.exist_cap || !h.exist_pih || h.exist_wgt {
        return crate::error::located(Error::InvalidBitstream);
    }
    h.exist_wgt = true;
    if !r.enough_bytes(2) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    let size_bytes = r.u16().wrapping_sub(2) as u32;
    let bands_exist = size_bytes / 2;
    if size_bytes & 1 != 0 {
        return crate::error::located(Error::BitstreamTooShort);
    }
    if bands_exist as usize > MAX_BANDS {
        return crate::error::located(Error::InvalidBitstream);
    }
    if !r.enough_bytes(size_bytes) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    for b in 0..bands_exist as usize {
        h.gain[b] = r.u8();
        h.priority[b] = r.u8();
    }
    Ok(())
}

fn get_nonlinearity(r: &mut BitReader<'_>, d: &mut HeaderDynamic) -> Result<()> {
    if !r.enough_bytes(3) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    let _size = r.u16();
    d.tnlt = r.u8();
    if d.tnlt == 1 {
        if !r.enough_bytes(2) {
            return crate::error::located(Error::BitstreamTooShort);
        }
        let v = r.u16();
        d.tnlt_sigma = (v >> 15) as u8;
        d.tnlt_alpha = v & 0x7FFF;
    } else if d.tnlt == 2 {
        if !r.enough_bytes(9) {
            return crate::error::located(Error::BitstreamTooShort);
        }
        d.tnlt_t1 = r.u32();
        d.tnlt_t2 = r.u32();
        d.tnlt_e = r.u8();
    } else {
        return crate::error::located(Error::InvalidBitstream);
    }
    Ok(())
}

fn get_cwd(r: &mut BitReader<'_>, h: &mut HeaderConst) -> Result<()> {
    if !r.enough_bytes(3) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    if r.u16() != 3 {
        return crate::error::located(Error::InvalidBitstream);
    }
    h.sd = r.u8() as i32;
    Ok(())
}

fn get_cts(r: &mut BitReader<'_>, d: &mut HeaderDynamic) -> Result<()> {
    if d.exist_cts {
        return crate::error::located(Error::InvalidBitstream);
    }
    d.exist_cts = true;
    if !r.enough_bytes(4) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    if r.u16() != 4 {
        return crate::error::located(Error::InvalidBitstream);
    }
    d.cf = r.fields_2x4()[1];
    let [e1, e2] = r.fields_2x4();
    d.cf_e1 = e1;
    d.cf_e2 = e2;
    Ok(())
}

fn get_crg(r: &mut BitReader<'_>, h: &HeaderConst, d: &mut HeaderDynamic) -> Result<()> {
    if d.exist_crg {
        return crate::error::located(Error::InvalidBitstream);
    }
    d.exist_crg = true;
    let n = h.comps_num as u32;
    if !r.enough_bytes(2 + n * 4) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    if r.u16() as u32 != 2 + n * 4 {
        return crate::error::located(Error::InvalidBitstream);
    }
    if n as usize > MAX_COMPONENTS {
        return crate::error::located(Error::InvalidBitstream);
    }
    for c in 0..n as usize {
        d.xcrg[c] = r.u16();
        d.ycrg[c] = r.u16();
    }
    Ok(())
}

fn get_extension(r: &mut BitReader<'_>) -> Result<()> {
    if !r.enough_bytes(4) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    let size_bytes = r.u16();
    let _tcom = r.u16();
    let size_bytes = size_bytes.wrapping_sub(4) as u32;
    if !r.enough_bytes(size_bytes) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    r.add_padding(size_bytes);
    Ok(())
}

/// `get_header()`: every marker from SOC up to, not including, the first slice.
pub(crate) fn get_header(
    r: &mut BitReader<'_>,
    h: &mut HeaderConst,
    d: &mut HeaderDynamic,
) -> Result<()> {
    *d = HeaderDynamic::default();
    if !r.enough_bytes(2) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    if r.u16() != SOC {
        return crate::error::located(Error::InvalidBitstream);
    }
    get_capabilities(r, h)?;
    get_picture_header(r, h, d)?;
    loop {
        if !r.enough_bytes(2) {
            return crate::error::located(Error::BitstreamTooShort);
        }
        match r.u16() {
            CDT => get_component_table(r, h)?,
            WGT => get_weights_table(r, h)?,
            NLT => get_nonlinearity(r, d)?,
            CWD => get_cwd(r, h)?,
            CTS => get_cts(r, d)?,
            CRG => get_crg(r, h, d)?,
            COM => get_extension(r)?,
            SLH => {
                r.offset -= 2;
                if !h.exist_cap || !h.exist_pih || !h.exist_cdt || !h.exist_wgt {
                    return crate::error::located(Error::InvalidBitstream);
                }
                if d.fq == 0 {
                    for c in 1..h.comps_num as usize {
                        if h.bit_depth[0] != h.bit_depth[c] {
                            return crate::error::located(Error::InvalidBitstream);
                        }
                    }
                    if d.bw < h.bit_depth[0] || d.bw > 20 {
                        return crate::error::located(Error::InvalidBitstream);
                    }
                }
                if h.cpih != 0 {
                    for c in 1..h.comps_num as usize {
                        if h.sx[c] != h.sx[0] || h.sy[c] != h.sy[0] {
                            return crate::error::located(Error::InvalidBitstream);
                        }
                    }
                }
                if h.cpih == 3 && (!d.exist_cts || !d.exist_crg) {
                    return crate::error::located(Error::InvalidBitstream);
                }
                return Ok(());
            }
            _ => return crate::error::located(Error::InvalidBitstream),
        }
    }
}

pub(crate) fn get_slice_header(r: &mut BitReader<'_>) -> Result<u16> {
    if !r.enough_bytes(SLICE_HEADER_SIZE) {
        return crate::error::located(Error::BitstreamTooShort);
    }
    if r.u16() != SLH {
        return crate::error::located(Error::InvalidBitstream);
    }
    if r.u16() != 4 {
        return crate::error::located(Error::InvalidBitstream);
    }
    Ok(r.u16())
}

/// `svt_jpeg_xs_get_format_from_params()`. `None` is `COLOUR_FORMAT_INVALID`.
pub(crate) fn format_from_params(comps: u32, sx: &[u32], sy: &[u32]) -> Option<ColourFormat> {
    match comps {
        3 => match (sx[0], sx[1], sx[2], sy[0], sy[1], sy[2]) {
            (1, 1, 1, 1, 1, 1) => Some(ColourFormat::Yuv444),
            (1, 2, 2, 1, 1, 1) => Some(ColourFormat::Yuv422),
            (1, 2, 2, 1, 2, 2) => Some(ColourFormat::Yuv420),
            _ => None,
        },
        4 => match (sx[0], sx[1], sx[2], sx[3], sy[0], sy[1], sy[2], sy[3]) {
            (1, 1, 1, 1, 1, 1, 1, 1) => Some(ColourFormat::FourComponents),
            (1, 2, 2, 1, 1, 1, 1, 1) => Some(ColourFormat::Yuv422Alpha),
            _ => None,
        },
        1 => Some(ColourFormat::Gray),
        _ => None,
    }
}

/// `svt_jpeg_xs_get_rgb_format()`.
pub(crate) fn rgb_format(format: Option<ColourFormat>, cpih: u8) -> Option<ColourFormat> {
    if cpih == 1 {
        match format {
            Some(ColourFormat::Yuv444) => return Some(ColourFormat::Rgb),
            Some(ColourFormat::FourComponents) => return Some(ColourFormat::Rgba),
            _ => {}
        }
    }
    format
}

/// The result of [`probe_frame`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameInfo {
    /// Bytes from SOC through EOC, or Lcod when `fast_search` could use it.
    pub frame_size: u32,
    /// Output geometry; `format` is `None` when the sampling is not one of the named formats.
    pub layout: Option<ImageLayout>,
}

fn be16(b: &[u8], i: usize) -> u32 {
    (b.get(i).copied().unwrap_or(0) as u32) << 8 | b.get(i + 1).copied().unwrap_or(0) as u32
}

/// Finds the size of the first frame in `buf` by walking its markers.
///
/// Ports `svt_jpeg_xs_decoder_get_single_frame_size_with_proxy()`. With
/// `fast_search` a non-zero Lcod ends the walk at the first slice header.
/// That fast result can exceed the available input length; it does not validate
/// that the complete frame is present or that its payload can be decoded.
pub fn probe_frame(buf: &[u8], fast_search: bool, proxy: ProxyMode) -> Result<FrameInfo> {
    probe_frame_details(buf, fast_search, proxy).map(|details| details.info)
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(feature = "zencodec"), allow(dead_code))]
pub(crate) struct ProbeDetails {
    pub info: FrameInfo,
    pub uniform_precision: bool,
    pub msb_capable: bool,
}

pub(crate) fn probe_frame_details(
    buf: &[u8],
    fast_search: bool,
    proxy: ProxyMode,
) -> Result<ProbeDetails> {
    if buf.is_empty() {
        return crate::error::located(Error::BadParameter);
    }
    let size = buf.len() as u64;
    let (mut comps_num, mut sd, mut decomp_h, mut decomp_v) = (-1i32, 0i32, -1i32, -1i32);
    let mut cpih = 0u8;
    let (mut sx, mut sy) = ([99u32; 8], [99u32; 8]);
    let mut bands_num_exists = -1i32;
    let mut expected = 0u32;
    let mut offset = 0u64;
    let mut begun = false;
    let (mut width, mut height, mut bit_depth) = (0u32, 0u32, 0u32);
    let mut bit_depths = [0u8; 8];
    let mut uniform_precision = true;
    let mut msb_capable = true;
    let (mut bw, mut fq) = (0u8, 0u8);
    let mut layout = None;
    let at8 = |i: u64| buf.get(i as usize).copied().unwrap_or(0) as u32;

    loop {
        if offset + 2 > size {
            return crate::error::located(Error::BitstreamTooShort);
        }
        let marker = be16(buf, offset as usize) as u16;
        match marker {
            SOC => offset += 2,
            PIH => {
                if begun {
                    return crate::error::located(Error::InvalidBitstream);
                }
                if offset + 28 > size {
                    return crate::error::located(Error::BitstreamTooShort);
                }
                let header_size = be16(buf, offset as usize + 2) as u64;
                if offset + header_size + 2 > size {
                    return crate::error::located(Error::BitstreamTooShort);
                }
                expected = be16(buf, offset as usize + 4) << 16 | be16(buf, offset as usize + 6);
                width = be16(buf, offset as usize + 12);
                height = be16(buf, offset as usize + 14);
                comps_num = at8(offset + 20) as i32;
                bw = at8(offset + 23) as u8;
                fq = (at8(offset + 24) >> 4) as u8;
                cpih = (at8(offset + 25) & 0xF) as u8;
                decomp_h = (at8(offset + 26) >> 4) as i32;
                decomp_v = (at8(offset + 26) & 0xF) as i32;
                offset += 2 + header_size;
            }
            CWD => {
                if begun {
                    return crate::error::located(Error::InvalidBitstream);
                }
                if offset + 4 > size {
                    return crate::error::located(Error::BitstreamTooShort);
                }
                let header_size = be16(buf, offset as usize + 2) as u64;
                sd = at8(offset + 4) as i32;
                offset += 2 + header_size;
            }
            CDT => {
                if begun {
                    return crate::error::located(Error::InvalidBitstream);
                }
                if offset + 4 > size {
                    return crate::error::located(Error::BitstreamTooShort);
                }
                let header_size = be16(buf, offset as usize + 2) as u64;
                if offset + header_size + 2 > size {
                    return crate::error::located(Error::BitstreamTooShort);
                }
                if !(1..=SPEC_MAX_COMPONENTS).contains(&comps_num) {
                    return crate::error::located(Error::InvalidBitstream);
                }
                if (2 * comps_num + 2) as u64 > header_size {
                    return crate::error::located(Error::InvalidBitstream);
                }
                let mut o = offset + 4;
                for c in 0..comps_num as usize {
                    if c == 0 {
                        bit_depth = at8(o);
                    }
                    bit_depths[c] = at8(o) as u8;
                    sx[c] = at8(o + 1) >> 4;
                    sy[c] = at8(o + 1) & 0xF;
                    o += 2;
                }
                offset += 2 + header_size;
            }
            CAP | WGT | NLT | CTS | CRG | COM => {
                if begun {
                    return crate::error::located(Error::InvalidBitstream);
                }
                if offset + 4 > size {
                    return crate::error::located(Error::BitstreamTooShort);
                }
                offset += 2 + be16(buf, offset as usize + 2) as u64;
            }
            SLH => {
                if offset + 6 > size {
                    return crate::error::located(Error::BitstreamTooShort);
                }
                offset += 2 + be16(buf, offset as usize + 2) as u64;
                if !begun {
                    begun = true;
                    if comps_num < 1
                        || comps_num as usize > MAX_COMPONENTS
                        || decomp_h < 0
                        || decomp_v < 0
                        || sd >= comps_num
                    {
                        return crate::error::located(Error::InvalidBitstream);
                    }
                    uniform_precision = bit_depths[1..comps_num as usize]
                        .iter()
                        .all(|&depth| depth == bit_depths[0]);
                    let rct_precinct = cpih == 1
                        && comps_num >= 3
                        && comps_num - sd >= 3
                        && (0..3).all(|c| sx[c] == 1 && sy[c] == 1);
                    msb_capable = cpih == 0 || rct_precinct;
                    if fq == 0 && (!uniform_precision || bw < bit_depths[0] || bw > 20) {
                        return crate::error::located(Error::InvalidBitstream);
                    }
                    bands_num_exists = sd;
                    for c in 0..(comps_num - sd) as usize {
                        if sx[c] < 1 || sy[c] < 1 || sx[c] > 2 || sy[c] > sx[c] {
                            return crate::error::located(Error::InvalidBitstream);
                        }
                        let nx = decomp_h;
                        let ny = decomp_v - (sy[c] as i32 - 1);
                        if ny < 0 || ny > nx {
                            return crate::error::located(Error::InvalidBitstream);
                        }
                        bands_num_exists += 2 * ny + nx + 1;
                    }
                    let format = rgb_format(format_from_params(comps_num as u32, &sx, &sy), cpih);
                    let mut planes = [PlaneLayout::default(); 4];
                    let (mut w, mut h) = (width, height);
                    for c in 0..comps_num as usize {
                        if (c as i32) < comps_num - sd {
                            planes[c] = PlaneLayout {
                                width: width >> (sx[c] - 1),
                                height: height >> (sy[c] - 1),
                            };
                        } else {
                            planes[c] = PlaneLayout { width, height };
                        }
                    }
                    let ss = match proxy {
                        ProxyMode::Full => 0,
                        ProxyMode::Half => 1,
                        ProxyMode::Quarter => 2,
                    };
                    if ss != 0 {
                        w = (w + (1 << ss) - 1) >> ss;
                        h = (h + (1 << ss) - 1) >> ss;
                        for p in planes.iter_mut().take(comps_num as usize) {
                            p.width = (p.width + (1 << ss) - 1) >> ss;
                            p.height = (p.height + (1 << ss) - 1) >> ss;
                        }
                    }
                    let pixel = if bit_depth <= 8 { 1u64 } else { 2 };
                    for p in planes.iter().take(comps_num as usize) {
                        if p.width as u64 * p.height as u64 * pixel > u32::MAX as u64 {
                            return crate::error::located(Error::InvalidBitstream);
                        }
                    }
                    layout = format.map(|format| ImageLayout {
                        width: w,
                        height: h,
                        bit_depth: bit_depth as u8,
                        format,
                        plane_count: comps_num as u8,
                        planes,
                    });
                    if fast_search && expected != 0 {
                        return Ok(ProbeDetails {
                            info: FrameInfo {
                                frame_size: expected,
                                layout,
                            },
                            uniform_precision,
                            msb_capable,
                        });
                    }
                }
            }
            EOC => {
                offset += 2;
                return Ok(ProbeDetails {
                    info: FrameInfo {
                        frame_size: offset as u32,
                        layout,
                    },
                    uniform_precision,
                    msb_capable,
                });
            }
            _ => {
                if !begun || bands_num_exists < 0 {
                    return crate::error::located(Error::InvalidBitstream);
                }
                if (marker >> 12) != 0 {
                    return crate::error::located(Error::InvalidBitstream);
                }
                if offset + 3 > size {
                    return crate::error::located(Error::BitstreamTooShort);
                }
                let precinct_size = ((marker as u32) << 8) | at8(offset + 2);
                if precinct_size > PRECINCT_MAX_BYTES {
                    return crate::error::located(Error::InvalidBitstream);
                }
                offset += precinct_size as u64 + 5;
                offset += (bands_num_exists as u64 * 2).div_ceil(8);
            }
        }
    }
}

// PackHeaders.c. Header construction consumes the same fields as parsing.
pub(crate) fn write_header(
    w: &mut crate::writer::BitWriter<'_>,
    pi: &crate::pi::Pi,
    h: &HeaderConst,
    d: &HeaderDynamic,
    lossless: bool,
    cap_compat: bool,
) -> u32 {
    w.u16(SOC);
    w.u16(CAP);
    let support420 = pi.components[..pi.comps_num as usize]
        .iter()
        .any(|c| c.sy > 1);
    if cap_compat && !support420 && !lossless && d.rl == 0 {
        w.u16(2);
    } else {
        w.u16(4);
        for bit in [0, 0, 0, 0, support420 as u8, 0, lossless as u8, 0, d.rl] {
            w.bit(bit);
        }
        w.align();
    }
    w.u16(PIH);
    w.u16(PICTURE_HEADER_SIZE as u16);
    let lcod_offset = w.offset;
    w.u32(d.lcod);
    w.u16(h.ppih as u16);
    w.u16(h.plev as u16);
    w.u16(pi.width as u16);
    w.u16(pi.height as u16);
    w.u16(h.precinct_width as u16);
    w.u16(pi.precincts_per_slice as u16);
    w.u8(pi.comps_num as u8);
    w.u8(pi.coeff_group_size as u8);
    w.u8(pi.significance_group_size as u8);
    w.u8(d.bw);
    w.fields_2x4(d.fq, 4);
    w.fields_134(0, 0, h.cpih);
    w.fields_2x4(pi.decom_h as u8, pi.decom_v as u8);
    let samples = u64::from(pi.width) * u64::from(pi.comps_num);
    let enforced_long = pi.decom_v == 0 && (16376..32752).contains(&samples);
    w.bit(enforced_long as u8);
    w.bit(d.rl);
    w.bits2(d.qpih);
    w.bits2(d.fs);
    w.bits2(d.rm);
    w.u16(CDT);
    w.u16((2 * pi.comps_num + 2) as u16);
    for c in 0..pi.comps_num as usize {
        w.u8(h.bit_depth[c]);
        w.bits4(pi.components[c].sx as u8);
        w.bits4(pi.components[c].sy as u8);
    }
    w.u16(WGT);
    w.u16((2 * pi.bands_num_exists + 2) as u16);
    for b in 0..pi.bands_num_all as usize {
        let g = pi.global_band_info[b];
        if g.comp_id != crate::pi::BAND_NOT_EXIST {
            let band = pi.components[g.comp_id as usize].bands[g.band_id as usize];
            w.u8(band.gain);
            w.u8(band.priority);
        }
    }
    w.align();
    lcod_offset
}

pub(crate) fn write_slice_header(w: &mut crate::writer::BitWriter<'_>, idx: u16) {
    w.u16(SLH);
    w.u16(4);
    w.u16(idx);
}

pub(crate) fn write_packet_header(
    w: &mut crate::writer::BitWriter<'_>,
    long: bool,
    raw: u8,
    data: u32,
    gcli: u32,
    sign: u32,
) -> u32 {
    // Drop the whole header if its window is exhausted, as PackHeaders.c does.
    let bytes = if long { 7 } else { 5 };
    if w.offset as usize + bytes > w.mem.len() {
        w.offset += bytes as u32;
        return w.used_bits() - if long { 15 } else { 11 };
    }
    if long {
        w.u8((raw << 7) | ((data >> 13) & 127) as u8);
        w.u8((data >> 5) as u8);
        w.u8((((data & 31) << 3) | ((gcli >> 17) & 7)) as u8);
        w.u8((gcli >> 9) as u8);
        w.u8((gcli >> 1) as u8);
        w.u8((((gcli & 1) << 7) | ((sign >> 8) & 127)) as u8);
        w.u8(sign as u8);
    } else {
        w.u8((raw << 7) | ((data >> 8) & 127) as u8);
        w.u8(data as u8);
        w.u8((gcli >> 5) as u8);
        w.u8((((gcli & 31) << 3) | ((sign >> 8) & 7)) as u8);
        w.u8(sign as u8);
    }
    w.used_bits() - if long { 15 } else { 11 }
}
