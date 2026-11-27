use std::fmt;
use std::thread;
use std::time::Duration;

use feder_core::transport::HidTransport;

use crate::report::{self, BUFFER_LEN, Status};

/// How often a reply is read again while the device reports "busy".
const MAX_READS: usize = 20;
/// Pause between repeated reads.
const RETRY_PAUSE: Duration = Duration::from_millis(25);

/// Errors of a Razer request.
#[derive(Debug)]
pub enum RazerError {
    Transport(feder_core::Error),
    /// The device did not answer (wireless mouse asleep or out of range).
    NoResponse,
    Unsupported,
    Failure,
    /// Still busy after all retries.
    Busy,
    Protocol(String),
}

impl fmt::Display for RazerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RazerError::Transport(e) => write!(f, "{e}"),
            RazerError::NoResponse => f.write_str("no response (asleep or out of range)"),
            RazerError::Unsupported => f.write_str("not supported"),
            RazerError::Failure => f.write_str("command failed"),
            RazerError::Busy => f.write_str("device stayed busy"),
            RazerError::Protocol(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for RazerError {}

impl From<feder_core::Error> for RazerError {
    fn from(e: feder_core::Error) -> Self {
        RazerError::Transport(e)
    }
}

impl From<RazerError> for feder_core::Error {
    fn from(e: RazerError) -> Self {
        match e {
            RazerError::Transport(e) => e,
            RazerError::Unsupported => feder_core::Error::Unsupported,
            RazerError::NoResponse => feder_core::Error::Timeout,
            other => feder_core::Error::Protocol(other.to_string()),
        }
    }
}

/// Talks to one Razer device.
#[derive(Debug)]
pub struct Razer<T> {
    transport: T,
    txid: u8,
    delay: Duration,
}

/// Converts the raw battery level (0–255) to percent.
pub fn battery_percent(raw: u8) -> u8 {
    ((u16::from(raw) * 100 + 127) / 255) as u8
}

impl<T: HidTransport> Razer<T> {
    /// `delay` is the pause between sending a request and reading the reply
    /// (wireless receivers need about 35 ms, wired mice almost none).
    pub fn new(transport: T, txid: u8, delay: Duration) -> Self {
        Razer {
            transport,
            txid,
            delay,
        }
    }

    pub fn txid(&self) -> u8 {
        self.txid
    }

    pub fn set_txid(&mut self, txid: u8) {
        self.txid = txid;
    }

    pub fn set_delay(&mut self, delay: Duration) {
        self.delay = delay;
    }

    pub fn transport(&mut self) -> &mut T {
        &mut self.transport
    }

    pub fn into_inner(self) -> T {
        self.transport
    }

    /// Sends a request and returns the 80 argument bytes of the reply.
    /// Replies to other commands (stale or from another application) and
    /// "busy" replies are read again.
    pub fn get(&mut self, class: u8, id: u8, size: u8, args: &[u8]) -> Result<Vec<u8>, RazerError> {
        self.send(&report::request(self.txid, class, id, size, args))
    }

    /// Sends a complete request report (as built by [`report::request`]) and
    /// returns the argument bytes of the reply.
    pub fn send(&mut self, request: &[u8]) -> Result<Vec<u8>, RazerError> {
        if request.len() != BUFFER_LEN {
            return Err(RazerError::Protocol(format!(
                "request has {} bytes instead of {BUFFER_LEN}",
                request.len()
            )));
        }
        let (class, id) = (request[7], request[8]);
        self.transport.set_feature(request)?;
        let pause = |d: Duration| {
            if !d.is_zero() {
                thread::sleep(d);
            }
        };
        pause(self.delay);
        let retry = if self.delay.is_zero() {
            Duration::ZERO
        } else {
            RETRY_PAUSE
        };
        for _ in 0..MAX_READS {
            let mut buf = [0u8; BUFFER_LEN];
            self.transport.get_feature(&mut buf)?;
            if let Some(reply) = report::parse(&buf)
                && reply.class == class
                && reply.id == id
            {
                match reply.status {
                    Status::Success => return Ok(reply.args),
                    Status::Busy | Status::New => {}
                    Status::NoResponse => return Err(RazerError::NoResponse),
                    Status::Unsupported => return Err(RazerError::Unsupported),
                    Status::Failure => return Err(RazerError::Failure),
                    Status::Other(s) => {
                        return Err(RazerError::Protocol(format!("unknown status {s}")));
                    }
                }
            }
            pause(retry);
        }
        Err(RazerError::Busy)
    }

    /// Firmware version (major, minor).
    pub fn firmware(&mut self) -> Result<(u8, u8), RazerError> {
        let a = self.get(0x00, 0x81, 0x02, &[])?;
        Ok((a[0], a[1]))
    }

    /// Device mode: 0x00 normal, 0x03 driver.
    pub fn device_mode(&mut self) -> Result<u8, RazerError> {
        Ok(self.get(0x00, 0x84, 0x02, &[])?[0])
    }

    /// Polling rate in Hz (`None` for an unknown code).
    pub fn polling_hz(&mut self) -> Result<Option<u16>, RazerError> {
        let code = self.get(0x00, 0x85, 0x01, &[])?[0];
        Ok(match code {
            0x01 => Some(1000),
            0x02 => Some(500),
            0x08 => Some(125),
            _ => None,
        })
    }

    /// Current DPI (x, y).
    pub fn dpi(&mut self) -> Result<(u16, u16), RazerError> {
        let a = self.get(0x04, 0x85, 0x07, &[0x00])?;
        Ok((
            u16::from_be_bytes([a[1], a[2]]),
            u16::from_be_bytes([a[3], a[4]]),
        ))
    }

    /// DPI stages: active stage (1-based) and the (x, y) values.
    pub fn dpi_stages(&mut self) -> Result<(u8, Vec<(u16, u16)>), RazerError> {
        let a = self.get(0x04, 0x86, 0x26, &[0x01])?;
        let (active, count) = (a[1], usize::from(a[2]).min(5));
        let stages = (0..count)
            .map(|i| {
                let s = &a[3 + i * 7..3 + i * 7 + 7];
                (
                    u16::from_be_bytes([s[1], s[2]]),
                    u16::from_be_bytes([s[3], s[4]]),
                )
            })
            .collect();
        Ok((active, stages))
    }

    /// Raw battery level, 0–255.
    pub fn battery_raw(&mut self) -> Result<u8, RazerError> {
        Ok(self.get(0x07, 0x80, 0x02, &[])?[1])
    }

    pub fn charging(&mut self) -> Result<bool, RazerError> {
        Ok(self.get(0x07, 0x84, 0x02, &[])?[1] != 0)
    }

    /// Seconds without movement before the mouse sleeps.
    pub fn idle_seconds(&mut self) -> Result<u16, RazerError> {
        let a = self.get(0x07, 0x83, 0x02, &[])?;
        Ok(u16::from_be_bytes([a[0], a[1]]))
    }

    /// IDs of the controls whose assignment can be read (02:84).
    pub fn button_ids(&mut self) -> Result<Vec<u8>, RazerError> {
        let a = self.get(0x02, 0x84, 0x16, &[])?;
        let count = usize::from(a[0]).min(21);
        Ok(a[1..=count].to_vec())
    }

    /// Assignment of one control (02:8C): `bank` 0 is the active view, 1 the
    /// stored profile; `layer` 0 normal, 1 HyperShift. Returns the seven
    /// function bytes.
    pub fn button_function(&mut self, bank: u8, id: u8, layer: u8) -> Result<[u8; 7], RazerError> {
        let a = self.get(0x02, 0x8C, 0x0A, &[bank, id, layer])?;
        if a[0] != bank || a[1] != id {
            return Err(RazerError::Protocol(format!(
                "assignment reply for bank {} control {:#04X}, asked for bank {bank} control {id:#04X}",
                a[0], a[1]
            )));
        }
        let mut f = [0u8; 7];
        f.copy_from_slice(&a[3..10]);
        Ok(f)
    }

    /// Brightness of one LED (0–255), as stored (VARSTORE).
    pub fn led_brightness(&mut self, led: u8) -> Result<u8, RazerError> {
        Ok(self.get(0x0F, 0x84, 0x03, &[0x01, led, 0x00])?[2])
    }

    /// Effect record of one LED as the device reports it (0F:82). Few
    /// sources mention this read; the probe tries it.
    pub fn led_effect(&mut self, led: u8) -> Result<Vec<u8>, RazerError> {
        let a = self.get(0x0F, 0x82, 0x0C, &[0x01, led])?;
        Ok(a[..12].to_vec())
    }

    /// Low-battery threshold, raw (0–255 scale).
    pub fn low_battery_raw(&mut self) -> Result<u8, RazerError> {
        Ok(self.get(0x07, 0x81, 0x01, &[])?[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_scale() {
        assert_eq!(battery_percent(0), 0);
        assert_eq!(battery_percent(255), 100);
        assert_eq!(battery_percent(128), 50);
        assert_eq!(battery_percent(0xC8), 78);
    }
}
