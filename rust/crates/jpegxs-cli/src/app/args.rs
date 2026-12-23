use super::{Error, Result};
use jpeg_xs::raw::EncoderSessionConfig;
use jpeg_xs::{
    ColourFormat, CpuProfile, DecoderConfig, FrameRate, LevelSelection, ProfileSelection,
    ProxyMode, QuantType, RateControl, SignHandling, VerticalPrediction,
};
use std::{collections::BTreeMap, ffi::OsString, path::PathBuf};

pub(super) const ENC: &[&str] = &[
    "--show-bands",
    "-v",
    "-i",
    "-w",
    "-h",
    "--colour-format",
    "--input-depth",
    "--input-msb-aligned",
    "--bpp",
    "-n",
    "--limit-fps",
    "--fps",
    "-b",
    "--no-progress",
    "--packetization-mode",
    "--decomp_v",
    "--decomp_h",
    "--quantization",
    "--slice-height",
    "--coding-signs",
    "--coding-sigf",
    "--coding-vpred",
    "--rc",
    "--coding-raw",
    "--cap-compat",
    "--color-transform",
    "--lossless",
    "--stream-profile",
    "--stream-level",
    "--asm",
    "--profile",
    "--lp",
    "--help",
];
pub(super) const DEC: &[&str] = &[
    "-v",
    "--force-decode",
    "-i",
    "-n",
    "--find-bitstream-header",
    "--limit-fps",
    "--packetization-mode",
    "-o",
    "--proxy-mode",
    "--output-msb-aligned",
    "--asm",
    "--lp",
    "--help",
];
pub(super) struct Args(BTreeMap<String, OsString>);
impl Args {
    pub(super) fn parse(values: impl IntoIterator<Item = OsString>, encode: bool) -> Result<Self> {
        let known = if encode { ENC } else { DEC };
        let mut args = values.into_iter();
        let mut map = BTreeMap::new();
        while let Some(key) = args.next() {
            let key = key
                .into_string()
                .map_err(|_| Error::usage("option names must be valid Unicode"))?;
            if !known.contains(&key.as_str()) && key != "--version" {
                let suggestion = known
                    .iter()
                    .min_by_key(|candidate| distance(&key, candidate));
                let hint = suggestion
                    .filter(|c| distance(&key, c) <= 3)
                    .map_or(String::new(), |c| format!(" Did you mean {c}?"));
                return Err(Error::usage(format!("unknown option {key:?}.{hint}")));
            }
            if map.contains_key(&key) {
                return Err(Error::usage(format!(
                    "option {key} appears more than once; specify it once"
                )));
            }
            let value = if ["--help", "--version", "--find-bitstream-header"]
                .contains(&key.as_str())
            {
                OsString::from("1")
            } else {
                let value = args
                    .next()
                    .ok_or_else(|| Error::usage(format!("{key} requires a value")))?;
                if value.to_string_lossy().starts_with('-') {
                    return Err(Error::usage(format!(
                        "{key} requires a nonnegative value or a filename (use an absolute path for names beginning with '-')"
                    )));
                }
                value
            };
            map.insert(key, value);
        }
        Ok(Self(map))
    }
    pub(super) fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }
    pub(super) fn text<'a>(&'a self, key: &str, default: &'a str) -> Result<&'a str> {
        self.0.get(key).map_or(Ok(default), |v| {
            v.to_str()
                .ok_or_else(|| Error::usage(format!("{key} requires a Unicode value")))
        })
    }
    fn required(&self, key: &str) -> Result<()> {
        if self.has(key) {
            Ok(())
        } else {
            Err(Error::usage(format!("missing required option {key}")))
        }
    }
    pub(super) fn path(&self, key: &str, required: bool) -> Result<Option<PathBuf>> {
        if required {
            self.required(key)?;
        }
        self.0.get(key).map(|v| {
            if v.is_empty() || v == "-" {
                Err(Error::usage(format!("{key} requires a file path; stdin/stdout '-' is not supported by this raw-file compatibility interface")))
            } else { Ok(PathBuf::from(v)) }
        }).transpose()
    }
    pub(super) fn number(&self, key: &str, default: u32) -> Result<u32> {
        self.0.get(key).map_or(Ok(default), |_| {
            integer(self.text(key, "")?).map_err(|e| Error::usage(format!("{key}: {e}")))
        })
    }
    pub(super) fn flag(&self, key: &str, default: bool) -> Result<bool> {
        match self.number(key, u32::from(default))? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Error::usage(format!("{key} must be 0 or 1"))),
        }
    }
    pub(super) fn common(&self, encode: bool) -> Result<Common> {
        let fps = self.number("--limit-fps", 0)?;
        if fps > 240 {
            return Err(Error::usage("--limit-fps must be 0 (unpaced) or 1–240"));
        }
        let verbose = self.number("-v", 2)?;
        if verbose > 6 {
            return Err(Error::usage(
                "-v must be 0–6; 0 is quiet, 2 prints settings and a final summary",
            ));
        }
        let input = self.path("-i", true)?.unwrap();
        let output = self.path(if encode { "-b" } else { "-o" }, false)?;
        Ok(Common {
            input,
            output,
            frames: self.number("-n", 0)?,
            fps,
            verbose,
            packet: self.flag("--packetization-mode", false)?,
            progress: encode && !self.flag("--no-progress", false)? && verbose > 0,
            asm: self.text("--asm", "max")?.to_owned(),
        })
    }
    fn workers(&self) -> Result<usize> {
        let requested = self.number("--lp", 0)?;
        // Preserve the CLI's minimum-work default, not the library's auto-worker default.
        Ok((requested as usize)
            .max(1)
            .min(std::thread::available_parallelism().map_or(1, usize::from)))
    }
    fn signaled_frame_rate(&self) -> Result<Option<FrameRate>> {
        let Some(value) = self.0.get("--fps") else {
            return Ok(None);
        };
        let text = value
            .to_str()
            .ok_or_else(|| Error::usage("--fps requires a Unicode N or N/D value"))?;
        let parse_part = |part: &str| {
            part.parse::<u32>().map_err(|_| {
                Error::usage(format!(
                    "--fps expects frames/second as N or N/D with positive decimal integers, got {text:?}"
                ))
            })
        };
        let (n, d) = if let Some((n, d)) = text.split_once('/') {
            if d.contains('/') {
                return Err(Error::usage(format!(
                    "--fps expects one optional denominator, got {text:?}"
                )));
            }
            (parse_part(n)?, parse_part(d)?)
        } else {
            (parse_part(text)?, 1)
        };
        FrameRate::new(n, d).map(Some).map_err(|_| {
            Error::usage(format!(
                "--fps numerator and denominator must be positive, got {text:?}"
            ))
        })
    }
    pub(super) fn encoder(&self) -> Result<EncoderSessionConfig> {
        for key in ["-w", "-h", "--colour-format", "--input-depth"] {
            self.required(key)?;
        }
        let lossless = self.flag("--lossless", false)?;
        if !lossless {
            self.required("--bpp")?;
        }
        let (bpp_numerator, bpp_denominator) = bpp(self.text("--bpp", "0")?)?;
        let format = match self.text("--colour-format", "")? {
            "yuv420" => ColourFormat::Yuv420,
            "yuv422" => ColourFormat::Yuv422,
            "yuv444" => ColourFormat::Yuv444,
            "rgb" => ColourFormat::Rgb,
            "rgbp" => ColourFormat::PackedYuv444OrRgb,
            "rgba" => ColourFormat::Rgba,
            "yuva444" => ColourFormat::FourComponents,
            "yuva422" => ColourFormat::Yuv422Alpha,
            v => {
                return Err(Error::usage(format!(
                    "unsupported --colour-format {v:?}; use yuv420, yuv422, yuv444, rgb, rgbp, rgba, yuva444 or yuva422 (grayscale encoding is unsupported)"
                )));
            }
        };
        let quantization = match self.number("--quantization", 0)? {
            0 => QuantType::Deadzone,
            1 => QuantType::Uniform,
            _ => {
                return Err(Error::usage(
                    "--quantization must be 0 (deadzone) or 1 (uniform)",
                ));
            }
        };
        let rate_control = match self.number("--rc", 1)? {
            0 => RateControl::PerPrecinct,
            1 => RateControl::PerPrecinctMovePadding,
            2 => RateControl::PerSlice,
            3 => RateControl::PerSliceMaxRate,
            _ => return Err(Error::usage("--rc must be 0, 1, 2 or 3")),
        };
        let signs = match self.number("--coding-signs", 0)? {
            0 => SignHandling::Off,
            1 => SignHandling::Fast,
            2 => SignHandling::Full,
            _ => {
                return Err(Error::usage(
                    "--coding-signs must be 0 (off), 1 (fast) or 2 (full)",
                ));
            }
        };
        let vertical_prediction = match self.number("--coding-vpred", 0)? {
            0 => VerticalPrediction::Disabled,
            1 => VerticalPrediction::ZeroResidual,
            2 => VerticalPrediction::ZeroCoefficients,
            _ => return Err(Error::usage("--coding-vpred must be 0, 1 or 2")),
        };
        let cpu_profile = match self.text("--profile", "latency")? {
            "latency" => CpuProfile::LowLatency,
            "cpu" => CpuProfile::LowCpu,
            _ => {
                return Err(Error::usage(
                    "--profile must be latency or cpu; stream declarations use --stream-profile",
                ));
            }
        };
        let cfg = EncoderSessionConfig {
            width: self.number("-w", 0)?,
            height: self.number("-h", 0)?,
            bit_depth: narrow(self.number("--input-depth", 0)?, "--input-depth")?,
            format,
            bpp_numerator,
            bpp_denominator,
            decom_v: narrow(self.number("--decomp_v", 2)?, "--decomp_v")?,
            decom_h: narrow(self.number("--decomp_h", 5)?, "--decomp_h")?,
            slice_height: self.number("--slice-height", 16)?,
            quantization,
            rate_control,
            signs,
            significance: self.flag("--coding-sigf", true)?,
            vertical_prediction,
            raw_mode_disabled: !self.flag("--coding-raw", true)?,
            cap_compat: self.flag("--cap-compat", false)?,
            lossless,
            msb_aligned: self.flag("--input-msb-aligned", false)?,
            color_transform: self.flag("--color-transform", false)?,
            cpu_profile,
            threads: self.workers()?,
            slice_packetization: self.flag("--packetization-mode", false)?,
            profile_override: codeword(self.text("--stream-profile", "auto")?, true)?,
            level_override: codeword(self.text("--stream-level", "auto")?, false)?,
        };
        if !(4..=65535).contains(&cfg.width) || !(1..=65535).contains(&cfg.height) {
            return Err(Error::usage("dimensions must be -w 4–65535 and -h 1–65535"));
        }
        if !(8..=14).contains(&cfg.bit_depth) {
            return Err(Error::usage(
                "--input-depth must be 8–14; depths above 8 use little-endian 16-bit words",
            ));
        }
        if cfg.decom_v > 2 || cfg.decom_h == 0 || cfg.decom_h > 5 || cfg.decom_h < cfg.decom_v {
            return Err(Error::usage(
                "use --decomp_v 0–2 and --decomp_h 1–5, with horizontal >= vertical",
            ));
        }
        if matches!(
            format,
            ColourFormat::Yuv420 | ColourFormat::Yuv422 | ColourFormat::Yuv422Alpha
        ) && !cfg.width.is_multiple_of(2)
        {
            return Err(Error::usage("subsampled input requires an even width"));
        }
        if format == ColourFormat::Yuv420 && (!cfg.height.is_multiple_of(2) || cfg.decom_v == 0) {
            return Err(Error::usage(
                "yuv420 requires an even height and --decomp_v 1 or 2",
            ));
        }
        if cfg.slice_height == 0
            || (cfg.slice_height < cfg.height && !cfg.slice_height.is_multiple_of(1 << cfg.decom_v))
        {
            return Err(Error::usage(
                "--slice-height must be positive and interior slices must be a multiple of 2^decomp_v",
            ));
        }
        if cfg.color_transform
            && (format != ColourFormat::Rgb || cpu_profile != CpuProfile::LowLatency)
        {
            return Err(Error::usage(
                "--color-transform 1 requires --colour-format rgb --profile latency",
            ));
        }
        if cfg.lossless
            && (cfg.msb_aligned
                || cfg.slice_packetization
                || (cfg.color_transform && cfg.bit_depth > 12))
        {
            return Err(Error::usage(
                "--lossless 1 cannot combine with MSB input, packet encoding, or RCT at 13/14 bits",
            ));
        }
        if format == ColourFormat::PackedYuv444OrRgb && cpu_profile == CpuProfile::LowCpu {
            return Err(Error::usage(
                "rgbp requires --profile latency; use planar rgb with --profile cpu",
            ));
        }
        if !lossless && bpp_numerator == 0 {
            return Err(Error::usage(
                "--bpp must be positive unless --lossless 1 is set",
            ));
        }
        self.flag("--show-bands", false)?;
        let frame_rate = self.signaled_frame_rate()?;
        let profile_text = self.text("--stream-profile", "auto")?;
        let profile = if profile_text == "auto" {
            ProfileSelection::Automatic
                .resolve(&cfg)
                .map_err(|e| Error::usage(format!("automatic stream profile: {e}")))?
        } else {
            codeword(profile_text, true)?
        };
        let level_text = self.text("--stream-level", "auto")?;
        let level = if level_text == "auto" {
            let frame_bytes = if cfg.lossless {
                None
            } else {
                let bytes =
                    (u64::from(cfg.width) * u64::from(cfg.height) * u64::from(cfg.bpp_numerator)
                        / u64::from(cfg.bpp_denominator))
                    .div_ceil(8);
                Some(u32::try_from(bytes).map_err(|_| {
                    Error::usage("--bpp produces a frame larger than the JPEG XS byte limit")
                })?)
            };
            LevelSelection::Automatic
                .resolve(&cfg, frame_rate, frame_bytes)
                .map_err(|e| Error::usage(format!("automatic stream level: {e}")))?
        } else {
            codeword(level_text, false)?
        };
        Ok(EncoderSessionConfig {
            profile_override: profile,
            level_override: level,
            ..cfg
        })
    }
    pub(super) fn decoder(&self) -> Result<DecoderConfig> {
        let proxy = match self.number("--proxy-mode", 0)? {
            0 => ProxyMode::Full,
            1 => ProxyMode::Half,
            2 => ProxyMode::Quarter,
            _ => {
                return Err(Error::usage(
                    "--proxy-mode must be 0 (full), 1 (half) or 2 (quarter)",
                ));
            }
        };
        Ok(DecoderConfig {
            output_format: jpeg_xs::DecoderOutputFormat::Planar,
            proxy,
            threads: self.workers()?,
            msb_aligned: self.flag("--output-msb-aligned", false)?,
        })
    }
}
pub(super) struct Common {
    pub input: PathBuf,
    pub output: Option<PathBuf>,
    pub frames: u32,
    pub fps: u32,
    pub verbose: u32,
    pub packet: bool,
    pub progress: bool,
    pub asm: String,
}
fn narrow(v: u32, key: &str) -> Result<u8> {
    u8::try_from(v).map_err(|_| Error::usage(format!("{key} is out of range")))
}
fn integer(v: &str) -> std::result::Result<u32, String> {
    let (digits, radix) = if v.starts_with("0x") || v.starts_with("0X") {
        (&v[2..], 16)
    } else if v.len() > 1 && v.starts_with('0') {
        (&v[1..], 8)
    } else {
        (v, 10)
    };
    u32::from_str_radix(digits, radix)
        .map_err(|_| format!("expected a nonnegative 32-bit integer, got {v:?}"))
}
fn bpp(v: &str) -> Result<(u32, u32)> {
    if let Some((whole, fraction)) = v.split_once(['.', ',']) {
        if whole.is_empty()
            || fraction.is_empty()
            || !whole.bytes().all(|c| c.is_ascii_digit())
            || !fraction.bytes().all(|c| c.is_ascii_digit())
        {
            return Err(Error::usage(
                "--bpp expects an integer or decimal such as 4, 3.75 or 0.5",
            ));
        }
        let denominator = u32::checked_pow(
            10,
            u32::try_from(fraction.len())
                .map_err(|_| Error::usage("--bpp has too many decimal places"))?,
        )
        .ok_or_else(|| Error::usage("--bpp has too many decimal places"))?;
        let numerator = whole
            .parse::<u32>()
            .ok()
            .and_then(|n| n.checked_mul(denominator))
            .and_then(|n| fraction.parse::<u32>().ok().and_then(|f| n.checked_add(f)))
            .ok_or_else(|| Error::usage("--bpp exceeds the 32-bit rational range"))?;
        Ok((numerator, denominator))
    } else {
        Ok((integer(v).map_err(Error::usage)?, 1))
    }
}
fn codeword(v: &str, profile: bool) -> Result<u16> {
    let names: &[(&str, u16)] = if profile {
        &[
            ("auto", 0),
            ("light422", 0x1500),
            ("light444", 0x1a00),
            ("lightsubline422", 0x2500),
            ("main420", 0x3240),
            ("main422", 0x3540),
            ("main444", 0x3a40),
            ("main4444", 0x3e40),
            ("high420", 0x4240),
            ("high444", 0x4a40),
            ("high4444", 0x4e40),
            ("chigh444", 0x4a44),
        ]
    } else {
        &[
            ("auto", 0xffff),
            ("unrestricted", 0),
            ("1k-1", 1 << 10),
            ("2k-1", 4 << 10),
            ("4k-1", 8 << 10),
            ("4k-2", 9 << 10),
            ("4k-3", 10 << 10),
            ("5k-1", 11 << 10),
            ("8k-1", 12 << 10),
            ("8k-2", 13 << 10),
            ("8k-3", 14 << 10),
            ("10k-1", 16 << 10),
        ]
    };
    let n = names
        .iter()
        .find(|(name, _)| *name == v)
        .map(|(_, n)| *n)
        .or_else(|| integer(v).ok().and_then(|n| u16::try_from(n).ok()));
    match n {
        Some(n) if (profile && n != 0xffff) || (!profile && n != 0xfffe) => Ok(n),
        _ => Err(Error::usage(format!(
            "invalid --stream-{} {v:?}; use a listed name or a 16-bit hex/decimal codeword",
            if profile { "profile" } else { "level" }
        ))),
    }
}
fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.bytes().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.bytes().enumerate() {
            let old = row[j + 1];
            row[j + 1] = (diagonal + usize::from(x != y))
                .min(row[j] + 1)
                .min(old + 1);
            diagonal = old;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    // Ported from pinned TestStreamProfileLevelCli.cc; C controls stay in the
    // upstream ledger until its execution accounting is explicitly migrated.
    fn parse(extra: &[&str]) -> Args {
        Args::parse(
            [
                "-i",
                "dummy_input.yuv",
                "-w",
                "256",
                "-h",
                "256",
                "--colour-format",
                "yuv422",
                "--input-depth",
                "8",
                "--bpp",
                "8",
            ]
            .into_iter()
            .chain(extra.iter().copied())
            .map(OsString::from),
            true,
        )
        .unwrap()
    }
    #[test]
    fn defaults_to_auto_when_flags_not_provided() {
        let c = parse(&[]).encoder().unwrap();
        assert_eq!(c.profile_override, 0x4a44);
        assert_eq!(c.level_override, 12);
    }
    #[test]
    fn profile_name_is_parsed_to_ppih_value() {
        assert_eq!(
            parse(&["--stream-profile", "main444"])
                .encoder()
                .unwrap()
                .profile_override,
            0x3a40
        );
    }
    #[test]
    fn profile_name_high4444() {
        assert_eq!(
            parse(&["--stream-profile", "high4444"])
                .encoder()
                .unwrap()
                .profile_override,
            0x4e40
        );
    }
    #[test]
    fn profile_auto_keyword_explicitly_selects_auto() {
        assert_eq!(
            parse(&["--stream-profile", "auto"])
                .encoder()
                .unwrap()
                .profile_override,
            0x4a44
        );
    }
    #[test]
    fn profile_raw_hex_value_is_accepted() {
        assert_eq!(
            parse(&["--stream-profile", "0x3540"])
                .encoder()
                .unwrap()
                .profile_override,
            0x3540
        );
    }
    #[test]
    fn unrecognized_profile_name_fails_verification() {
        assert!(
            parse(&["--stream-profile", "not-a-real-profile"])
                .encoder()
                .is_err()
        );
    }
    #[test]
    fn level_name_is_parsed_to_plev_value() {
        assert_eq!(
            parse(&["--stream-level", "4k-1"])
                .encoder()
                .unwrap()
                .level_override,
            8 << 10
        );
    }
    #[test]
    fn level_auto_keyword_explicitly_selects_auto() {
        assert_eq!(
            parse(&["--stream-level", "auto"])
                .encoder()
                .unwrap()
                .level_override,
            12
        );
    }
    #[test]
    fn level_unrestricted_name_is_distinct_from_auto_sentinel() {
        assert_eq!(
            parse(&["--stream-level", "unrestricted"])
                .encoder()
                .unwrap()
                .level_override,
            0
        );
    }
    #[test]
    fn level_raw_hex_value_with_sublevel_is_accepted() {
        assert_eq!(
            parse(&["--stream-level", "0x0810"])
                .encoder()
                .unwrap()
                .level_override,
            0x0810
        );
    }
    #[test]
    fn unrecognized_level_name_fails_verification() {
        assert!(
            parse(&["--stream-level", "not-a-real-level"])
                .encoder()
                .is_err()
        );
    }
    #[test]
    fn profile_and_level_can_be_overridden_together() {
        let c = parse(&["--stream-profile", "high444", "--stream-level", "8k-1"])
            .encoder()
            .unwrap();
        assert_eq!(c.profile_override, 0x4a40);
        assert_eq!(c.level_override, 12 << 10);
    }
    #[test]
    fn fps_rational_drives_auto_level_independently_of_pacing() {
        let c = parse(&["--fps", "30000/1001", "--limit-fps", "20"])
            .encoder()
            .unwrap();
        assert_eq!(c.level_override, (1 << 10) | 12);
    }
    #[test]
    fn invalid_fps_values_have_specific_usage_errors() {
        for value in ["0", "1/0", "1/2/3", "abc"] {
            let err = format!("{:?}", parse(&["--fps", value]).encoder().unwrap_err());
            assert!(err.contains("--fps"), "{value}: {err}");
        }
    }
    #[test]
    fn yuv400_is_rejected() {
        let a = Args::parse(
            [
                "-w",
                "256",
                "-h",
                "256",
                "--colour-format",
                "yuv400",
                "--input-depth",
                "8",
                "--bpp",
                "8",
            ]
            .map(OsString::from),
            true,
        )
        .unwrap();
        assert!(a.encoder().is_err());
    }
    #[test]
    fn decimal_bpp_and_overflow() {
        assert_eq!(bpp("3.75").unwrap(), (375, 100));
        assert_eq!(bpp("0,05").unwrap(), (5, 100));
        for s in ["NaN", "1e20", "-2", "3.0000000000000000000001", "3.5x"] {
            assert!(bpp(s).is_err(), "{s}");
        }
    }
    #[test]
    fn duplicate_and_missing_values_are_errors() {
        for a in [
            vec!["-w", "64", "-w", "64"],
            vec!["-i"],
            vec!["--unknown", "1"],
        ] {
            assert!(Args::parse(a.into_iter().map(OsString::from), true).is_err());
        }
    }
    #[test]
    fn decoder_header_search_is_valueless() {
        let a = Args::parse(
            [
                "-i",
                "a.jxs",
                "--find-bitstream-header",
                "--proxy-mode",
                "2",
            ]
            .map(OsString::from),
            false,
        )
        .unwrap();
        assert!(a.has("--find-bitstream-header"));
        assert_eq!(a.decoder().unwrap().proxy, ProxyMode::Quarter);
    }
}
