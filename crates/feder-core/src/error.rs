use std::fmt;
use std::io;

/// Errors shared by all Feder crates.
#[derive(Debug)]
pub enum Error {
    /// The operating system reported an I/O error.
    Io(io::Error),
    /// The device did not answer in time.
    Timeout,
    /// The device answered, but not in the expected way.
    Protocol(String),
    /// The device or firmware does not support the request.
    Unsupported,
    /// The request was refused before it was sent (e.g. a write on a read-only transport).
    Refused(String),
    /// A settings or data file could not be parsed.
    InvalidData(String),
}

/// Result type used throughout Feder.
pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "I/O error: {e}"),
            Error::Timeout => f.write_str("device did not answer in time"),
            Error::Protocol(msg) => write!(f, "protocol error: {msg}"),
            Error::Unsupported => f.write_str("not supported by this device"),
            Error::Refused(msg) => write!(f, "request refused: {msg}"),
            Error::InvalidData(msg) => write!(f, "invalid data: {msg}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}
