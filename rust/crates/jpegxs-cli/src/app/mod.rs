mod args;
mod help;
mod io;
mod run;
use std::{io::Write, process::ExitCode};

#[derive(Debug)]
struct Error {
    code: u8,
    message: String,
}
type Result<T> = std::result::Result<T, Error>;
impl Error {
    fn usage(message: impl Into<String>) -> Self {
        Self {
            code: 2,
            message: message.into(),
        }
    }
    fn codec(message: impl Into<String>) -> Self {
        Self {
            code: 1,
            message: message.into(),
        }
    }
    fn io(message: impl Into<String>) -> Self {
        Self::codec(message)
    }
    fn from_io(e: std::io::Error) -> Self {
        Self::io(format!("file I/O failed: {e}"))
    }
    fn from_codec(e: jpeg_xs::At<jpeg_xs::Error>) -> Self {
        Self::codec(e.error().to_string())
    }
    fn context(mut self, text: impl AsRef<str>) -> Self {
        self.message = format!("{}: {}", text.as_ref(), self.message);
        self
    }
}
pub(super) fn main(encode: bool) -> ExitCode {
    let name = if encode { "jpegxs-enc" } else { "jpegxs-dec" };
    let values: Vec<_> = std::env::args_os().skip(1).collect();
    let result = if values.iter().any(|v| v == "--help") {
        std::io::stdout()
            .lock()
            .write_all(help::text(encode).as_bytes())
            .map_err(Error::from_io)
    } else if values.iter().any(|v| v == "--version") {
        writeln!(
            std::io::stdout().lock(),
            "{name} {} (Rust JPEG XS; SVT-style arguments)",
            env!("CARGO_PKG_VERSION")
        )
        .map_err(Error::from_io)
    } else {
        args::Args::parse(values, encode).and_then(|args| run::run(args, encode))
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(
                std::io::stderr().lock(),
                "{name}: {}\nTry '{name} --help' for usage.",
                error.message
            );
            ExitCode::from(error.code)
        }
    }
}
