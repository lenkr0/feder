//! Capture files (`.fcap`): recorded HID traffic of one device.
//!
//! Captures are plain text so they can be reviewed in diffs and pasted into
//! GitHub issues:
//!
//! ```text
//! feder-capture 1
//! vid = "046D"
//! pid = "C547"
//! interface = "2"
//! product = "USB Receiver"
//! collections = "FF00:0001/7/7/0 FF00:0002/20/20/0"
//! ---
//! w  10 FF 83 B5 20 00 00        # pairing information, slot 1
//! r  11 FF 83 B5 20 08 40 93 …
//! to                             # read timed out
//! fg 00 1F 00 00 00 02 00 81 **  # ** = redacted (response) or wildcard (request)
//! ```
//!
//! [`Recorder`] produces captures from a live transport; [`Replay`] serves
//! them back so protocol code can be tested without hardware.

use std::ops::Range;
use std::time::Duration;

use crate::transport::{Collection, HidInfo, HidTransport};
use crate::{Error, Result};

/// First line of every capture file.
pub const MAGIC: &str = "feder-capture 1";

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Output report sent by Feder.
    Write,
    /// Input report received.
    Read,
    /// Feature report sent by Feder.
    SetFeature,
    /// Feature report read by Feder.
    GetFeature,
    /// A read that timed out.
    Timeout,
}

impl Op {
    fn tag(self) -> &'static str {
        match self {
            Op::Write => "w",
            Op::Read => "r",
            Op::SetFeature => "fs",
            Op::GetFeature => "fg",
            Op::Timeout => "to",
        }
    }

    fn from_tag(tag: &str) -> Option<Op> {
        Some(match tag {
            "w" => Op::Write,
            "r" => Op::Read,
            "fs" => Op::SetFeature,
            "fg" => Op::GetFeature,
            "to" => Op::Timeout,
            _ => return None,
        })
    }
}

/// One recorded event. `None` bytes are redacted (in responses) or match any
/// value (in requests).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub op: Op,
    pub data: Vec<Option<u8>>,
    pub note: Option<String>,
}

impl Event {
    pub fn new(op: Op, bytes: &[u8]) -> Self {
        Event {
            op,
            data: bytes.iter().copied().map(Some).collect(),
            note: None,
        }
    }

    fn matches(&self, actual: &[u8]) -> bool {
        self.data.len() == actual.len()
            && self
                .data
                .iter()
                .zip(actual)
                .all(|(e, a)| e.is_none_or(|e| e == *a))
    }

    fn bytes(&self) -> Vec<u8> {
        self.data.iter().map(|b| b.unwrap_or(0)).collect()
    }
}

/// A parsed capture file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capture {
    pub header: Vec<(String, String)>,
    pub events: Vec<Event>,
}

impl Capture {
    /// Builds a capture whose header describes `info`.
    pub fn new(info: &HidInfo) -> Self {
        let mut header = vec![
            ("vid".to_owned(), format!("{:04X}", info.vid)),
            ("pid".to_owned(), format!("{:04X}", info.pid)),
            ("version".to_owned(), format!("{:04X}", info.version)),
        ];
        if let Some(i) = info.interface {
            header.push(("interface".to_owned(), i.to_string()));
        }
        if let Some(p) = &info.product {
            header.push(("product".to_owned(), p.clone()));
        }
        let cols: Vec<String> = info
            .collections
            .iter()
            .map(|c| {
                format!(
                    "{:04X}:{:04X}/{}/{}/{}",
                    c.usage_page, c.usage, c.input_len, c.output_len, c.feature_len
                )
            })
            .collect();
        header.push(("collections".to_owned(), cols.join(" ")));
        Capture {
            header,
            events: Vec::new(),
        }
    }

    pub fn header(&self, key: &str) -> Option<&str> {
        self.header
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn set_header(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        match self.header.iter_mut().find(|(k, _)| k == key) {
            Some(entry) => entry.1 = value,
            None => self.header.push((key.to_owned(), value)),
        }
    }

    /// Reconstructs the transport description from the header.
    pub fn hid_info(&self) -> Result<HidInfo> {
        let hex16 = |key: &str| -> Result<u16> {
            let v = self
                .header(key)
                .ok_or_else(|| Error::InvalidData(format!("capture header lacks `{key}`")))?;
            u16::from_str_radix(v, 16)
                .map_err(|_| Error::InvalidData(format!("`{key}` is not hexadecimal")))
        };
        let collections = self
            .header("collections")
            .unwrap_or_default()
            .split_whitespace()
            .map(parse_collection)
            .collect::<Result<Vec<_>>>()?;
        Ok(HidInfo {
            vid: hex16("vid")?,
            pid: hex16("pid")?,
            version: hex16("version").unwrap_or(0),
            interface: self.header("interface").and_then(|i| i.parse().ok()),
            product: self.header("product").map(str::to_owned),
            collections,
        })
    }

    /// Parses the text format.
    pub fn parse(text: &str) -> Result<Self> {
        let mut lines = text.lines().enumerate();
        let first = lines.next().map(|(_, l)| l.trim());
        if first != Some(MAGIC) {
            return Err(Error::InvalidData(format!(
                "not a capture file (first line must be `{MAGIC}`)"
            )));
        }
        let err = |n: usize, msg: &str| Error::InvalidData(format!("line {}: {msg}", n + 1));

        let mut capture = Capture::default();
        let mut in_body = false;
        for (n, raw) in lines {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if !in_body {
                if line == "---" {
                    in_body = true;
                    continue;
                }
                let (key, value) = line
                    .split_once('=')
                    .ok_or_else(|| err(n, "expected `key = \"value\"`"))?;
                let value = unquote(value.trim()).ok_or_else(|| err(n, "value must be quoted"))?;
                capture.header.push((key.trim().to_owned(), value));
                continue;
            }
            let (body, note) = match line.split_once('#') {
                Some((b, c)) => (b.trim(), Some(c.trim().to_owned())),
                None => (line, None),
            };
            let mut parts = body.split_whitespace();
            let tag = parts.next().ok_or_else(|| err(n, "empty event"))?;
            let op = Op::from_tag(tag).ok_or_else(|| err(n, "unknown event tag"))?;
            let data = parts
                .map(|p| match p {
                    "**" | "??" => Ok(None),
                    _ => u8::from_str_radix(p, 16)
                        .map(Some)
                        .map_err(|_| err(n, "invalid hex byte")),
                })
                .collect::<Result<Vec<_>>>()?;
            capture.events.push(Event {
                op,
                data,
                note: note.filter(|c| !c.is_empty()),
            });
        }
        Ok(capture)
    }

    /// Serializes to the text format.
    pub fn to_text(&self) -> String {
        let mut out = String::from(MAGIC);
        out.push('\n');
        for (key, value) in &self.header {
            out.push_str(&format!("{key} = {}\n", quote(value)));
        }
        out.push_str("---\n");
        for event in &self.events {
            let mut line = format!("{:<2}", event.op.tag());
            for b in &event.data {
                match b {
                    Some(b) => line.push_str(&format!(" {b:02X}")),
                    None => line.push_str(" **"),
                }
            }
            if let Some(note) = &event.note {
                line.push_str(&format!("  # {note}"));
            }
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }
}

fn parse_collection(s: &str) -> Result<Collection> {
    let bad = || Error::InvalidData(format!("invalid collection `{s}`"));
    let (usage, lens) = s.split_once('/').ok_or_else(bad)?;
    let (page, usage) = usage.split_once(':').ok_or_else(bad)?;
    let lens: Vec<u16> = lens
        .split('/')
        .map(|l| l.parse().map_err(|_| bad()))
        .collect::<Result<_>>()?;
    let [input_len, output_len, feature_len] = lens[..] else {
        return Err(bad());
    };
    Ok(Collection {
        usage_page: u16::from_str_radix(page, 16).map_err(|_| bad())?,
        usage: u16::from_str_radix(usage, 16).map_err(|_| bad())?,
        input_len,
        output_len,
        feature_len,
    })
}

fn quote(s: &str) -> String {
    let escaped: String = s
        .chars()
        .filter(|c| !c.is_control())
        .flat_map(|c| match c {
            '"' | '\\' => vec!['\\', c],
            _ => vec![c],
        })
        .collect();
    format!("\"{escaped}\"")
}

fn unquote(s: &str) -> Option<String> {
    let inner = s.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            out.push(chars.next()?);
        } else {
            out.push(c);
        }
    }
    Some(out)
}

/// Records all traffic of the wrapped transport.
#[derive(Debug)]
pub struct Recorder<T> {
    inner: T,
    events: Vec<Event>,
}

impl<T: HidTransport> Recorder<T> {
    pub fn new(inner: T) -> Self {
        Recorder {
            inner,
            events: Vec::new(),
        }
    }

    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// Attaches a note to the most recent event.
    pub fn note(&mut self, note: impl Into<String>) {
        if let Some(last) = self.events.last_mut() {
            last.note = Some(note.into());
        }
    }

    /// Redacts `range` in the most recent response (input or feature report).
    pub fn redact_last_response(&mut self, range: Range<usize>, reason: &str) {
        if let Some(event) = self
            .events
            .iter_mut()
            .rev()
            .find(|e| matches!(e.op, Op::Read | Op::GetFeature))
        {
            for b in event.data.iter_mut().skip(range.start).take(range.len()) {
                *b = None;
            }
            event.note = Some(format!("redacted: {reason}"));
        }
    }

    /// Returns the transport and the recorded capture.
    pub fn finish(self) -> (T, Capture) {
        let mut capture = Capture::new(self.inner.info());
        capture.events = self.events;
        (self.inner, capture)
    }
}

impl<T: HidTransport> HidTransport for Recorder<T> {
    fn info(&self) -> &HidInfo {
        self.inner.info()
    }

    fn write_output(&mut self, report: &[u8]) -> Result<()> {
        self.inner.write_output(report)?;
        self.events.push(Event::new(Op::Write, report));
        Ok(())
    }

    fn read_input(&mut self, buf: &mut [u8], timeout: Duration) -> Result<Option<usize>> {
        let result = self.inner.read_input(buf, timeout)?;
        self.events.push(match result {
            Some(n) => Event::new(Op::Read, &buf[..n]),
            None => Event::new(Op::Timeout, &[]),
        });
        Ok(result)
    }

    fn set_feature(&mut self, report: &[u8]) -> Result<()> {
        self.inner.set_feature(report)?;
        self.events.push(Event::new(Op::SetFeature, report));
        Ok(())
    }

    fn get_feature(&mut self, buf: &mut [u8]) -> Result<usize> {
        let n = self.inner.get_feature(buf)?;
        self.events.push(Event::new(Op::GetFeature, &buf[..n]));
        Ok(n)
    }
}

/// Serves a capture as if it were the device.
///
/// Requests must match the recorded ones in order. Reads return the recorded
/// input reports; a recorded timeout or a pending request makes a read time
/// out. Recorded timeouts that the code under test does not wait for are
/// skipped, so tests do not depend on timing.
#[derive(Debug)]
pub struct Replay {
    info: HidInfo,
    events: Vec<Event>,
    pos: usize,
}

impl Replay {
    pub fn new(capture: &Capture) -> Result<Self> {
        Ok(Replay {
            info: capture.hid_info()?,
            events: capture.events.clone(),
            pos: 0,
        })
    }

    /// Number of recorded requests and responses not consumed yet.
    pub fn remaining(&self) -> usize {
        self.events[self.pos..]
            .iter()
            .filter(|e| e.op != Op::Timeout)
            .count()
    }

    fn skip_timeouts(&mut self) {
        while self
            .events
            .get(self.pos)
            .is_some_and(|e| e.op == Op::Timeout)
        {
            self.pos += 1;
        }
    }

    fn expect(&mut self, op: Op, actual: &[u8]) -> Result<()> {
        self.skip_timeouts();
        match self.events.get(self.pos) {
            Some(e) if e.op == op && e.matches(actual) => {
                self.pos += 1;
                Ok(())
            }
            Some(e) => Err(Error::Protocol(format!(
                "replay mismatch at event {}: expected {:?} {}, got {:?} {}",
                self.pos + 1,
                e.op,
                crate::guard::hex(&e.bytes()),
                op,
                crate::guard::hex(actual)
            ))),
            None => Err(Error::Protocol(format!(
                "replay exhausted, got {op:?} {}",
                crate::guard::hex(actual)
            ))),
        }
    }
}

impl HidTransport for Replay {
    fn info(&self) -> &HidInfo {
        &self.info
    }

    fn write_output(&mut self, report: &[u8]) -> Result<()> {
        self.expect(Op::Write, report)
    }

    fn read_input(&mut self, buf: &mut [u8], _timeout: Duration) -> Result<Option<usize>> {
        match self.events.get(self.pos) {
            Some(e) if e.op == Op::Read => {
                let bytes = e.bytes();
                let n = bytes.len().min(buf.len());
                buf[..n].copy_from_slice(&bytes[..n]);
                self.pos += 1;
                Ok(Some(n))
            }
            Some(e) if e.op == Op::Timeout => {
                self.pos += 1;
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    fn set_feature(&mut self, report: &[u8]) -> Result<()> {
        self.expect(Op::SetFeature, report)
    }

    fn get_feature(&mut self, buf: &mut [u8]) -> Result<usize> {
        self.skip_timeouts();
        match self.events.get(self.pos) {
            Some(e) if e.op == Op::GetFeature => {
                let bytes = e.bytes();
                let n = bytes.len().min(buf.len());
                buf[..n].copy_from_slice(&bytes[..n]);
                self.pos += 1;
                Ok(n)
            }
            _ => Err(Error::Protocol(format!(
                "replay: expected a recorded feature report at event {}",
                self.pos + 1
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> HidInfo {
        HidInfo {
            vid: 0x046D,
            pid: 0xC547,
            version: 0x0402,
            interface: Some(2),
            product: Some("USB \"Receiver\"".into()),
            collections: vec![
                Collection {
                    usage_page: 0xFF00,
                    usage: 1,
                    input_len: 7,
                    output_len: 7,
                    feature_len: 0,
                },
                Collection {
                    usage_page: 0xFF00,
                    usage: 2,
                    input_len: 20,
                    output_len: 20,
                    feature_len: 0,
                },
            ],
        }
    }

    #[test]
    fn text_round_trip() {
        let mut capture = Capture::new(&info());
        capture.events = vec![
            Event::new(Op::Write, &[0x10, 0xFF, 0x81, 0x02, 0, 0, 0]),
            Event {
                op: Op::Read,
                data: vec![Some(0x10), None, Some(0xAB)],
                note: Some("redacted: serial".into()),
            },
            Event::new(Op::Timeout, &[]),
        ];
        let text = capture.to_text();
        let parsed = Capture::parse(&text).unwrap();
        assert_eq!(parsed, capture);
        assert_eq!(parsed.hid_info().unwrap(), info());
        assert!(text.contains("r  10 ** AB  # redacted: serial"));
    }

    #[test]
    fn rejects_broken_files() {
        assert!(Capture::parse("hello").is_err());
        assert!(Capture::parse("feder-capture 1\nvid = 046D\n").is_err());
        assert!(Capture::parse("feder-capture 1\n---\nxx 01\n").is_err());
        assert!(Capture::parse("feder-capture 1\n---\nw 0G\n").is_err());
    }

    #[test]
    fn recorder_and_replay_agree() {
        let script = "feder-capture 1\nvid = \"046D\"\npid = \"C547\"\n\
            collections = \"FF00:0001/7/7/0\"\n---\n\
            w 10 01 00 1E 00 00 01\nto\nr 10 01 00 1E 04 02 01\n";
        let source = Replay::new(&Capture::parse(script).unwrap()).unwrap();
        let mut rec = Recorder::new(source);
        let mut buf = [0u8; 20];
        rec.write_output(&[0x10, 1, 0, 0x1E, 0, 0, 1]).unwrap();
        assert_eq!(
            rec.read_input(&mut buf, Duration::ZERO).unwrap(),
            None,
            "recorded timeout"
        );
        assert_eq!(rec.read_input(&mut buf, Duration::ZERO).unwrap(), Some(7));
        rec.redact_last_response(4..6, "test");
        let (_, capture) = rec.finish();
        assert_eq!(capture.events.len(), 3);
        assert_eq!(capture.events[2].data[4], None);
    }

    #[test]
    fn replay_checks_requests_and_skips_timeouts() {
        let script = "feder-capture 1\nvid = \"1532\"\npid = \"00B4\"\n---\n\
            to\nto\nfs 00 1F ??\nfg 02 1F 55\n";
        let mut replay = Replay::new(&Capture::parse(script).unwrap()).unwrap();
        assert!(replay.set_feature(&[0x00, 0x20, 0x00]).is_err());
        replay.set_feature(&[0x00, 0x1F, 0x99]).unwrap();
        let mut buf = [0u8; 3];
        assert_eq!(replay.get_feature(&mut buf).unwrap(), 3);
        assert_eq!(buf, [0x02, 0x1F, 0x55]);
        assert_eq!(replay.remaining(), 0);
        assert!(replay.write_output(&[1]).is_err());
    }
}
