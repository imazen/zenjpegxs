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

/// Native codec result with a `whereat` location trace on every error.
///
/// Match the underlying codec condition through [`whereat::At::error`]. The
/// trace is extended with `.at()` as failures cross public codec layers.
pub type Result<T> = core::result::Result<T, whereat::At<Error>>;

/// Create a located codec error at its propagation origin.
///
/// This is used on cold error exits; coefficient and bitstream hot loops keep
/// their ordinary bare control flow until an error is actually produced.
#[track_caller]
pub(crate) fn located<T>(error: Error) -> Result<T> {
    Err(whereat::at!(error))
}

#[cfg(feature = "zencodec")]
impl zencodec::errors::CategorizedError for Error {
    fn codec_name(&self) -> Option<&'static str> {
        Some("jpegxs")
    }

    fn category(&self) -> zencodec::ErrorCategory {
        use zencodec::ErrorCategory as C;
        use zencodec::errors::{
            ImageError, InternalKind, InvalidKind, RequestError, ResourceError,
        };
        match self {
            Error::InvalidBitstream => C::Image(ImageError::Malformed),
            Error::BitstreamTooShort => C::Image(ImageError::UnexpectedEof),
            Error::OutOfMemory => C::Resource(ResourceError::OutOfMemory),
            Error::EncodeFrame => C::Internal(InternalKind::Bug),
            Error::ConfigChange => C::Request(RequestError::Invalid(InvalidKind::State)),
            Error::BadParameter
            | Error::ImpossibleCompression
            | Error::UnsupportedConfiguration(_)
            | Error::ConformanceViolation(_) => {
                C::Request(RequestError::Invalid(InvalidKind::Parameters))
            }
        }
    }
}
