use core::fmt;

/// Failures reported by the encoder and decoder.
///
/// The variants mirror the `SvtJxsErrorType_t` codes the C library returns for
/// the same conditions; the differential tests compare them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A configuration value or caller buffer is invalid.
    BadParameter,
    /// The rate target cannot be met (`SvtJxsErrorUndefined` in C: budget below headers).
    ImpossibleCompression,
    /// Encoding a frame failed inside rate control or packing.
    EncodeFrame,
    /// The codestream violates the format or this decoder's limits.
    InvalidBitstream,
    /// The codestream ended early; more bytes may make it decodable.
    BitstreamTooShort,
    /// A later frame's constant header differs from the one the decoder was created for.
    ConfigChange,
    /// A requested policy combination is not implemented; no output was published.
    UnsupportedConfiguration(&'static str),
    /// A required conformance declaration cannot describe this input or configuration.
    ConformanceViolation(&'static str),
    /// An allocation failed.
    OutOfMemory,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Error::UnsupportedConfiguration(reason) | Error::ConformanceViolation(reason) => reason,
            Error::BadParameter => "bad parameter",
            Error::ImpossibleCompression => "rate target is too small for the headers",
            Error::EncodeFrame => "frame encoding failed",
            Error::InvalidBitstream => "invalid codestream",
            Error::BitstreamTooShort => "codestream too short",
            Error::ConfigChange => "picture configuration changed",
            Error::OutOfMemory => "allocation failed",
        })
    }
}

impl core::error::Error for Error {}

pub(crate) type Result<T> = core::result::Result<T, Error>;
