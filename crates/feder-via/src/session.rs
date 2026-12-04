//! Requests and replies over the VIA collection.

use std::fmt;
use std::time::{Duration, Instant};

use feder_core::transport::HidTransport;

use crate::protocol::{
    CUSTOM_GET, GET_KEYBOARD_VALUE, KEYMAP_GET_BUFFER, LAYER_COUNT, MAX_CHUNK, PROTOCOL_VERSION,
    REPORT_LEN, UNHANDLED,
};

/// Reply timeout. A keyboard on a cable answers within milliseconds.
const TIMEOUT: Duration = Duration::from_millis(500);

/// A failed VIA request.
#[derive(Debug)]
pub enum ViaError {
    Transport(feder_core::Error),
    /// No reply in time.
    Timeout,
    /// The firmware does not know the command.
    Unhandled,
    /// The keymap does not fit the 16-bit offsets of the protocol.
    TooLarge,
}

impl fmt::Display for ViaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ViaError::Transport(e) => write!(f, "{e}"),
            ViaError::Timeout => f.write_str("the keyboard did not answer in time"),
            ViaError::Unhandled => f.write_str("the firmware does not support this command"),
            ViaError::TooLarge => f.write_str("the keymap is larger than the protocol allows"),
        }
    }
}

impl std::error::Error for ViaError {}

impl From<feder_core::Error> for ViaError {
    fn from(e: feder_core::Error) -> Self {
        ViaError::Transport(e)
    }
}

/// A VIA keyboard behind a transport.
#[derive(Debug)]
pub struct Via<T> {
    transport: T,
    timeout: Duration,
}

impl<T: HidTransport> Via<T> {
    pub fn new(transport: T) -> Self {
        Via {
            transport,
            timeout: TIMEOUT,
        }
    }

    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    pub fn transport(&mut self) -> &mut T {
        &mut self.transport
    }

    pub fn into_inner(self) -> T {
        self.transport
    }

    /// Sends `command` with `args` and returns the 32-byte reply, which
    /// starts with the command byte.
    pub fn call(&mut self, command: u8, args: &[u8]) -> Result<[u8; REPORT_LEN], ViaError> {
        let mut report = [0u8; REPORT_LEN + 1];
        report[1] = command;
        let n = args.len().min(REPORT_LEN - 1);
        report[2..2 + n].copy_from_slice(&args[..n]);
        self.transport.write_output(&report)?;

        let deadline = Instant::now() + self.timeout;
        let mut buf = [0u8; REPORT_LEN + 1];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Some(n) = self.transport.read_input(&mut buf, left)? else {
                return Err(ViaError::Timeout);
            };
            if n == REPORT_LEN + 1 {
                let mut reply = [0u8; REPORT_LEN];
                reply.copy_from_slice(&buf[1..]);
                if reply[0] == command {
                    return Ok(reply);
                }
                if reply[0] == UNHANDLED {
                    return Err(ViaError::Unhandled);
                }
            }
            if left.is_zero() {
                return Err(ViaError::Timeout);
            }
        }
    }

    /// VIA protocol version.
    pub fn protocol_version(&mut self) -> Result<u16, ViaError> {
        let r = self.call(PROTOCOL_VERSION, &[])?;
        Ok(u16::from_be_bytes([r[1], r[2]]))
    }

    /// A keyboard value; the reply holds the value from byte 2 on.
    pub fn keyboard_value(&mut self, id: u8) -> Result<[u8; REPORT_LEN], ViaError> {
        self.call(GET_KEYBOARD_VALUE, &[id])
    }

    /// Number of keymap layers.
    pub fn layer_count(&mut self) -> Result<u8, ViaError> {
        Ok(self.call(LAYER_COUNT, &[])?[1])
    }

    /// The whole keymap, layer by layer and row by row.
    pub fn keymap(&mut self, layers: u8, rows: u8, cols: u8) -> Result<Vec<u16>, ViaError> {
        let total = usize::from(layers) * usize::from(rows) * usize::from(cols) * 2;
        if total > usize::from(u16::MAX) {
            return Err(ViaError::TooLarge);
        }
        let mut bytes = Vec::with_capacity(total);
        while bytes.len() < total {
            let offset = u16::try_from(bytes.len()).map_err(|_| ViaError::TooLarge)?;
            let size = (total - bytes.len()).min(usize::from(MAX_CHUNK));
            let [hi, lo] = offset.to_be_bytes();
            let r = self.call(KEYMAP_GET_BUFFER, &[hi, lo, size as u8])?;
            bytes.extend_from_slice(&r[4..4 + size]);
        }
        Ok(bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_be_bytes(c))
            .collect())
    }

    /// A custom value; the reply holds the value from byte 3 on.
    pub fn custom_value(&mut self, channel: u8, id: u8) -> Result<[u8; REPORT_LEN], ViaError> {
        self.call(CUSTOM_GET, &[channel, id])
    }
}
