use std::collections::VecDeque;
use std::time::{Duration, Instant};

use feder_core::transport::HidTransport;

use crate::features::{DEVICE_NAME, FEATURE_SET, ROOT};
use crate::{HidppError, LONG, LONG_LEN, SHORT, SHORT_LEN, VERY_LONG};

/// Result of a ping (root function "get protocol version").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ping {
    /// HID++ 2.0 or newer.
    V2 { major: u8, minor: u8 },
    /// Answers, but only speaks HID++ 1.0 (e.g. a receiver).
    V1,
    /// Not reachable (switched off, asleep, out of range) or slot empty.
    Offline,
}

/// One entry of a device's feature table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeatureEntry {
    pub index: u8,
    pub id: u16,
    pub flags: u8,
    pub version: u8,
}

/// Talks HID++ over one transport: sends requests and waits for the matching
/// reply, ignoring notifications and replies to other applications.
#[derive(Debug)]
pub struct Session<T> {
    transport: T,
    swid: u8,
    ping: u8,
    short_ok: bool,
    long_ok: bool,
    timeout: Duration,
    /// Reports that arrived while waiting for a reply (device events).
    events: VecDeque<Vec<u8>>,
}

/// At most this many unhandled events are kept.
const MAX_QUEUED_EVENTS: usize = 64;

impl<T: HidTransport> Session<T> {
    pub fn new(transport: T, swid: u8) -> Self {
        let info = transport.info();
        let has = |len: usize| {
            info.collections
                .iter()
                .any(|c| usize::from(c.output_len) == len)
        };
        let (short_ok, long_ok) = (has(SHORT_LEN), has(LONG_LEN));
        Session {
            transport,
            swid: swid & 0x0F,
            ping: 0x5A,
            short_ok,
            long_ok,
            timeout: Duration::from_millis(800),
            events: VecDeque::new(),
        }
    }

    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// How long a request waits for its reply.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    pub fn transport(&mut self) -> &mut T {
        &mut self.transport
    }

    pub fn into_inner(self) -> T {
        self.transport
    }

    fn send(&mut self, dev: u8, b2: u8, b3: u8, params: &[u8]) -> Result<(), HidppError> {
        let report = if params.len() <= 3 && self.short_ok {
            let mut r = vec![SHORT, dev, b2, b3, 0, 0, 0];
            r[4..4 + params.len()].copy_from_slice(params);
            r
        } else if params.len() <= 16 && self.long_ok {
            let mut r = vec![0; LONG_LEN];
            r[..4].copy_from_slice(&[LONG, dev, b2, b3]);
            r[4..4 + params.len()].copy_from_slice(params);
            r
        } else {
            return Err(HidppError::Transport(feder_core::Error::Unsupported));
        };
        self.transport.write_output(&report)?;
        Ok(())
    }

    fn wait<R>(
        &mut self,
        mut matcher: impl FnMut(&[u8]) -> Option<Result<R, HidppError>>,
    ) -> Result<R, HidppError> {
        let deadline = Instant::now() + self.timeout;
        let mut buf = [0u8; 64];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.transport.read_input(&mut buf, left)? {
                Some(n) => {
                    if let Some(result) = matcher(&buf[..n]) {
                        return result;
                    }
                    if self.events.len() < MAX_QUEUED_EVENTS {
                        self.events.push_back(buf[..n].to_vec());
                    }
                }
                None => return Err(HidppError::Timeout),
            }
        }
    }

    /// Returns the next device event: one that arrived during an earlier
    /// request, or the next input report within `timeout`.
    pub fn next_event(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, HidppError> {
        if let Some(event) = self.events.pop_front() {
            return Ok(Some(event));
        }
        let mut buf = [0u8; 64];
        Ok(self
            .transport
            .read_input(&mut buf, timeout)?
            .map(|n| buf[..n].to_vec()))
    }

    /// HID++ 2.0 feature call. Returns the reply parameters (report bytes 4..).
    pub fn call(
        &mut self,
        dev: u8,
        feature_index: u8,
        function: u8,
        params: &[u8],
    ) -> Result<Vec<u8>, HidppError> {
        let b3 = (function << 4) | self.swid;
        self.send(dev, feature_index, b3, params)?;
        self.wait(|r| {
            if r.len() < 5 || !matches!(r[0], SHORT | LONG | VERY_LONG) || r[1] != dev {
                return None;
            }
            if matches!(r[2], 0xFF | 0x8F) && r[3] == feature_index && r[4] == b3 {
                let code = r.get(5).copied().unwrap_or(0);
                return Some(Err(if r[2] == 0xFF {
                    HidppError::V2(code)
                } else {
                    HidppError::V1(code)
                }));
            }
            (r[2] == feature_index && r[3] == b3).then(|| Ok(r[4..].to_vec()))
        })
    }

    /// Sends a complete HID++ 2.0 request report (as built by
    /// [`crate::onboard::request`]) byte for byte and returns the reply
    /// parameters.
    pub fn call_report(&mut self, report: &[u8]) -> Result<Vec<u8>, HidppError> {
        if report.len() < 4 || !matches!(report[0], SHORT | LONG) {
            return Err(HidppError::Transport(feder_core::Error::Protocol(
                "not a HID++ request".into(),
            )));
        }
        let (dev, feature_index, b3) = (report[1], report[2], report[3]);
        self.transport.write_output(report)?;
        self.wait(|r| {
            if r.len() < 5 || !matches!(r[0], SHORT | LONG | VERY_LONG) || r[1] != dev {
                return None;
            }
            if matches!(r[2], 0xFF | 0x8F) && r[3] == feature_index && r[4] == b3 {
                let code = r.get(5).copied().unwrap_or(0);
                return Some(Err(if r[2] == 0xFF {
                    HidppError::V2(code)
                } else {
                    HidppError::V1(code)
                }));
            }
            (r[2] == feature_index && r[3] == b3).then(|| Ok(r[4..].to_vec()))
        })
    }

    /// Reads a HID++ 1.0 register (receivers). Returns report bytes 4...
    pub fn read_register(
        &mut self,
        dev: u8,
        register: u8,
        long: bool,
        params: &[u8],
    ) -> Result<Vec<u8>, HidppError> {
        if !self.short_ok {
            return Err(HidppError::Transport(feder_core::Error::Unsupported));
        }
        let sub = if long { 0x83 } else { 0x81 };
        let mut p = [0u8; 3];
        let n = params.len().min(3);
        p[..n].copy_from_slice(&params[..n]);
        self.transport
            .write_output(&[SHORT, dev, sub, register, p[0], p[1], p[2]])?;
        let echo = params.first().copied();
        self.wait(|r| {
            if r.len() < 5 || r[1] != dev {
                return None;
            }
            if r[2] == 0x8F && r[3] == sub && r[4] == register {
                return Some(Err(HidppError::V1(r.get(5).copied().unwrap_or(0))));
            }
            (r[2] == sub && r[3] == register && echo.is_none_or(|e| r[4] == e))
                .then(|| Ok(r[4..].to_vec()))
        })
    }

    /// Pings a device index.
    pub fn ping(&mut self, dev: u8) -> Result<Ping, HidppError> {
        self.ping = self.ping.wrapping_add(1);
        match self.call(dev, 0, 1, &[0, 0, self.ping]) {
            Ok(p) => Ok(Ping::V2 {
                major: byte(&p, 0)?,
                minor: byte(&p, 1)?,
            }),
            Err(HidppError::V1(0x01)) => Ok(Ping::V1),
            Err(e) if e.is_offline() => Ok(Ping::Offline),
            Err(e) => Err(e),
        }
    }

    /// Looks up the index of a feature. `None` if the device lacks it.
    pub fn get_feature(&mut self, dev: u8, id: u16) -> Result<Option<FeatureEntry>, HidppError> {
        let p = self.call(dev, 0, 0, &id.to_be_bytes())?;
        let index = byte(&p, 0)?;
        Ok((index != 0).then(|| FeatureEntry {
            index,
            id,
            flags: p.get(1).copied().unwrap_or(0),
            version: p.get(2).copied().unwrap_or(0),
        }))
    }

    /// Reads the complete feature table (root first).
    pub fn feature_table(&mut self, dev: u8) -> Result<Vec<FeatureEntry>, HidppError> {
        let mut table = vec![FeatureEntry {
            index: 0,
            id: ROOT,
            flags: 0,
            version: 0,
        }];
        let Some(set) = self.get_feature(dev, FEATURE_SET)? else {
            return Ok(table);
        };
        let count = byte(&self.call(dev, set.index, 0, &[])?, 0)?;
        for index in 1..=count {
            let p = self.call(dev, set.index, 1, &[index])?;
            table.push(FeatureEntry {
                index,
                id: u16::from_be_bytes([byte(&p, 0)?, byte(&p, 1)?]),
                flags: p.get(2).copied().unwrap_or(0),
                version: p.get(3).copied().unwrap_or(0),
            });
        }
        Ok(table)
    }

    /// Reads the marketing name and the device type (feature 0x0005).
    pub fn device_name(&mut self, dev: u8, index: u8) -> Result<(String, Option<u8>), HidppError> {
        let len = usize::from(byte(&self.call(dev, index, 0, &[])?, 0)?);
        let mut name = Vec::with_capacity(len);
        while name.len() < len {
            let offset = u8::try_from(name.len()).unwrap_or(u8::MAX);
            let chunk = self.call(dev, index, 1, &[offset])?;
            if chunk.is_empty() {
                break;
            }
            let take = (len - name.len()).min(chunk.len());
            name.extend_from_slice(&chunk[..take]);
        }
        let kind = self
            .call(dev, index, 2, &[])
            .ok()
            .and_then(|p| p.first().copied());
        let text = String::from_utf8_lossy(&name)
            .trim_end_matches('\0')
            .trim()
            .to_owned();
        Ok((text, kind))
    }

    /// Finds a feature in a table read before.
    pub fn find(table: &[FeatureEntry], id: u16) -> Option<u8> {
        table.iter().find(|f| f.id == id).map(|f| f.index)
    }

    /// Convenience: device name if the device has feature 0x0005.
    pub fn name_from_table(
        &mut self,
        dev: u8,
        table: &[FeatureEntry],
    ) -> Option<Result<(String, Option<u8>), HidppError>> {
        Self::find(table, DEVICE_NAME).map(|index| self.device_name(dev, index))
    }
}

/// Returns byte `i` of a reply or a protocol error if the reply is too short.
pub(crate) fn byte(p: &[u8], i: usize) -> Result<u8, HidppError> {
    p.get(i).copied().ok_or_else(|| {
        HidppError::Transport(feder_core::Error::Protocol(format!(
            "reply too short ({} bytes, needed {})",
            p.len(),
            i + 1
        )))
    })
}

#[cfg(test)]
mod tests {
    use feder_core::capture::{Capture, Replay};

    use super::*;

    fn replay(body: &str) -> Replay {
        let text = format!(
            "feder-capture 1\nvid = \"046D\"\npid = \"C09B\"\n\
             collections = \"FF00:0001/7/7/0 FF00:0002/20/20/0\"\n---\n{body}"
        );
        Replay::new(&Capture::parse(&text).unwrap()).unwrap()
    }

    #[test]
    fn ping_and_errors() {
        let mut s = Session::new(
            replay(
                "w 10 FF 00 1E 00 00 5B\n\
                 r 11 FF 00 1E 04 02 5B 00 00 00 00 00 00 00 00 00 00 00 00 00\n\
                 w 10 01 00 1E 00 00 5C\n\
                 r 10 01 8F 00 1E 09 00\n\
                 w 10 02 00 1E 00 00 5D\n\
                 r 10 02 8F 00 1E 01 00\n",
            ),
            0x0E,
        );
        assert_eq!(s.ping(0xFF).unwrap(), Ping::V2 { major: 4, minor: 2 });
        assert_eq!(s.ping(0x01).unwrap(), Ping::Offline);
        assert_eq!(s.ping(0x02).unwrap(), Ping::V1);
    }

    #[test]
    fn feature_table_and_name_ignore_foreign_traffic() {
        let mut s = Session::new(
            replay(
                // getFeature(0x0001) → index 1
                "w 10 FF 00 0E 00 01 00\n\
                 r 11 FF 00 0D 07 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00\n\
                 r 11 FF 00 0E 01 00 02 00 00 00 00 00 00 00 00 00 00 00 00 00\n\
                 w 10 FF 01 0E 00 00 00\n\
                 r 11 FF 01 0E 02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00\n\
                 w 10 FF 01 1E 01 00 00\n\
                 r 11 FF 01 1E 00 01 00 02 00 00 00 00 00 00 00 00 00 00 00 00\n\
                 w 10 FF 01 1E 02 00 00\n\
                 r 11 FF 05 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00\n\
                 r 11 FF 01 1E 00 05 00 00 00 00 00 00 00 00 00 00 00 00 00 00\n\
                 w 10 FF 02 0E 00 00 00\n\
                 r 11 FF 02 0E 05 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00\n\
                 w 10 FF 02 1E 00 00 00\n\
                 r 11 FF 02 1E 46 65 64 65 72 00 00 00 00 00 00 00 00 00 00 00\n\
                 w 10 FF 02 2E 00 00 00\n\
                 r 11 FF 02 2E 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00\n",
            ),
            0x0E,
        );
        let table = s.feature_table(0xFF).unwrap();
        let ids: Vec<u16> = table.iter().map(|f| f.id).collect();
        assert_eq!(ids, vec![0x0000, 0x0001, 0x0005]);
        let (name, kind) = s.name_from_table(0xFF, &table).unwrap().unwrap();
        assert_eq!(name, "Feder");
        assert_eq!(kind, Some(3));
        assert_eq!(s.into_inner().remaining(), 0);
    }

    #[test]
    fn hidpp20_error_reply() {
        let mut s = Session::new(
            replay("w 10 FF 03 1E 00 00 00\nr 10 FF FF 03 1E 09 00\n"),
            0x0E,
        );
        assert!(matches!(s.call(0xFF, 3, 1, &[]), Err(HidppError::V2(0x09))));
    }

    #[test]
    fn register_read_checks_sub_address() {
        let mut s = Session::new(
            replay(
                "w 10 FF 83 B5 20 00 00\n\
                 r 11 FF 83 B5 30 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00\n\
                 r 11 FF 83 B5 20 08 08 40 93 00 00 02 00 00 00 00 00 00 00 00\n",
            ),
            0x0E,
        );
        let p = s.read_register(0xFF, 0xB5, true, &[0x20]).unwrap();
        assert_eq!(&p[..5], &[0x20, 0x08, 0x08, 0x40, 0x93]);
    }
}
