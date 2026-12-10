use super::args::{DEC, ENC};
pub(super) fn text(encode: bool) -> String {
    let name = if encode { "jpegxs-enc" } else { "jpegxs-dec" };
    let usage = if encode {
        "-i input.yuv -b output.jxs -w 1920 -h 1080 --colour-format yuv422 --input-depth 10 --bpp 4"
    } else {
        "-i input.jxs -o output.yuv"
    };
    let mut out = format!(
        "{name} {} — safe Rust JPEG XS {}\n\nUsage: {name} {usage}\n\nSVT-style options (each requires a value unless marked as a flag):\n",
        env!("CARGO_PKG_VERSION"),
        if encode { "encoder" } else { "decoder" }
    );
    for option in if encode { ENC } else { DEC } {
        let description = match *option {
            "--help" => "Show this help (flag). Encoder -h means height, not help.",
            "-i" => {
                if encode {
                    "Headerless raw input file; no image/video transcoding."
                } else {
                    "JPEG XS input file, including concatenated frames."
                }
            }
            "-b" | "-o" => {
                "Output file; omit to validate/measure without writing. Existing files are replaced; input aliases are rejected."
            }
            "-w" => "Luma width: 4–65535; subsampled formats require even width.",
            "-h" => "Luma height: 1–65535; yuv420 requires even height.",
            "--colour-format" => {
                "yuv420/yuv422/yuv444/rgb/rgbp/rgba/yuva444/yuva422. rgb is planar R,G,B; rgbp is interleaved R,G,B."
            }
            "--proxy-mode" => {
                "0 full (default), 1 half, 2 quarter resolution; output dimensions follow the selected proxy."
            }
            "--input-depth" => {
                "8–14 bits. Above 8: little-endian 16-bit samples, normally LSB-aligned."
            }
            "--input-msb-aligned" => {
                "0/1; read samples from high bits of each 16-bit word (default 0)."
            }
            "--output-msb-aligned" => {
                "0/1; request high-bit alignment. Whole-frame colour transforms retain C's LSB behavior."
            }
            "--bpp" => {
                "Compressed bits/luma-pixel: e.g. 4, 3.75 or 0.5; required unless lossless. Decimal comma also accepted."
            }
            "-n" => {
                "Frame count; 0 means all complete frames (default). Larger explicit counts replay the input."
            }
            "--limit-fps" => {
                "0 disables pacing (default); otherwise 1–240 frames/s. Pacing only; use --fps for the declared sample rate."
            }
            "--fps" => {
                "Declared frame/field rate as N or N/D (for example 60 or 30000/1001); used for automatic stream level selection."
            }
            "--packetization-mode" => {
                "0 frame mode (default), 1 incremental slice mode. Lossless packet decoding falls back to frame mode."
            }
            "--decomp_v" => "Vertical decomposition 0–2 (default 2); yuv420 requires 1 or 2.",
            "--decomp_h" => "Horizontal decomposition 1–5 (default 5), at least decomp_v.",
            "--quantization" => "0 deadzone (default), 1 uniform.",
            "--slice-height" => {
                "Slice height in rows (default 16); interior slices must be a multiple of 2^decomp_v."
            }
            "--coding-signs" => "0 off (default), 1 fast, 2 full sign handling.",
            "--coding-sigf" => "0/1 significance coding (default 1).",
            "--coding-vpred" => "0 off (default), 1 zero residual, 2 zero coefficients.",
            "--rc" => {
                "0 precinct, 1 precinct/padding movement (default), 2 slice, 3 slice/max-rate."
            }
            "--coding-raw" => "0/1 raw packet coding (default 1); 0 clears the raw capability bit.",
            "--cap-compat" => "0/1 legacy empty-CAP compatibility (default 0).",
            "--color-transform" => {
                "0/1 reversible RGB transform (default 0); requires planar rgb and latency profile."
            }
            "--lossless" => {
                "0/1 variable-size exact coding (default 0); incompatible with MSB input and packet encoding."
            }
            "--stream-profile" => {
                "auto/light422/light444/lightsubline422/main420/main422/main444/main4444/high420/high444/high4444/chigh444, or a 16-bit codeword."
            }
            "--stream-level" => {
                "auto/unrestricted/1k-1/2k-1/4k-1/4k-2/4k-3/5k-1/8k-1/8k-2/8k-3/10k-1, or a 16-bit codeword."
            }
            "--profile" => {
                "latency (default) or cpu: encoder scheduling, not the declared stream profile."
            }
            "--lp" => {
                "Rust worker budget: 0 selects one worker (default); positive values are capped to available CPUs. SVT stage-thread counts differ."
            }
            "--asm" => {
                "c/mmx/sse/sse2/sse3/ssse3/sse4_1/sse4_2/avx/avx2/avx512/neon/max or 0–11. Runtime ceiling; legacy x86 tiers use the scalar family."
            }
            "--show-bands" => {
                "0/1; print geometry and serialized WGT band gain/priority pairs to stderr (default 0)."
            }
            "--no-progress" => "0/1; 1 suppresses progress (default 0).",
            "-v" => {
                "0–6 verbosity (default 2). 0 is quiet except errors; settings/progress/statistics go to stderr."
            }
            "--find-bitstream-header" => "Scan to the first SOC+CAP header (flag; no value).",
            "--force-decode" => {
                "0/1; on first-frame framing failure, attempt the checked frame decoder. Never disables codec validation."
            }
            _ => unreachable!(),
        };
        out.push_str(&format!("  {option:<25} {description}\n"));
    }
    out.push_str("  --version                 Print Rust backend version (flag; extension).\n\nInput/output component order is preserved; no colour conversion is performed.\nFile samples above 8 bits use little-endian u16 words. Filenames may be Unicode.\nUse file paths rather than '-'. Alternate-codec transcoding and media containers\nare deferred. Exit status: 0 success, 2 usage/configuration, 1 I/O/codec failure.\nStatistics include file I/O and pacing; they are not isolated codec benchmarks.\n");
    if cfg!(feature = "avx512") {
        out.push_str("This build includes AVX-512 kernels, selected only on supported CPUs.\n");
    } else {
        out.push_str(
            "This build omits AVX-512 kernels; enable the avx512 Cargo feature to include them.\n",
        );
    }
    out
}
