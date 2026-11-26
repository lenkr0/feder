use std::fmt;

/// Errors of a HID++ request.
#[derive(Debug)]
pub enum HidppError {
    /// The transport failed (device removed, request refused by the guard …).
    Transport(feder_core::Error),
    /// No matching reply in time.
    Timeout,
    /// HID++ 1.0 error reply (sub-ID 0x8F) with its error code.
    V1(u8),
    /// HID++ 2.0 error reply (feature index 0xFF) with its error code.
    V2(u8),
}

impl HidppError {
    /// HID++ 1.0: the device is not paired or not reachable.
    pub fn is_offline(&self) -> bool {
        matches!(
            self,
            HidppError::V1(0x04 | 0x08 | 0x09) | HidppError::Timeout
        )
    }
}

impl fmt::Display for HidppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HidppError::Transport(e) => write!(f, "{e}"),
            HidppError::Timeout => f.write_str("no reply"),
            HidppError::V1(code) => write!(f, "HID++ 1.0 error 0x{code:02X} ({})", v1_name(*code)),
            HidppError::V2(code) => write!(f, "HID++ 2.0 error 0x{code:02X} ({})", v2_name(*code)),
        }
    }
}

impl std::error::Error for HidppError {}

impl From<feder_core::Error> for HidppError {
    fn from(e: feder_core::Error) -> Self {
        HidppError::Transport(e)
    }
}

impl From<HidppError> for feder_core::Error {
    fn from(e: HidppError) -> Self {
        match e {
            HidppError::Transport(e) => e,
            HidppError::Timeout => feder_core::Error::Timeout,
            HidppError::V2(0x09) | HidppError::V2(0x07) => feder_core::Error::Unsupported,
            other => feder_core::Error::Protocol(other.to_string()),
        }
    }
}

fn v1_name(code: u8) -> &'static str {
    match code {
        0x01 => "invalid sub-ID",
        0x02 => "invalid address",
        0x03 => "invalid value",
        0x04 => "connect failed",
        0x05 => "too many devices",
        0x06 => "already exists",
        0x07 => "busy",
        0x08 => "unknown device",
        0x09 => "resource error",
        0x0A => "request unavailable",
        0x0B => "invalid parameter",
        0x0C => "wrong PIN",
        _ => "unknown",
    }
}

fn v2_name(code: u8) -> &'static str {
    match code {
        0x01 => "unknown",
        0x02 => "invalid argument",
        0x03 => "out of range",
        0x04 => "hardware error",
        0x05 => "not allowed",
        0x06 => "invalid feature index",
        0x07 => "invalid function",
        0x08 => "busy",
        0x09 => "unsupported",
        _ => "unknown",
    }
}
