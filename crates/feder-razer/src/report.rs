//! The 90-byte Razer report.
//!
//! | Offset | Field |
//! |---|---|
//! | 0 | status (0 in requests) |
//! | 1 | transaction ID |
//! | 2–3 | remaining packets (0) |
//! | 4 | protocol type (0) |
//! | 5 | data size |
//! | 6 | command class |
//! | 7 | command ID (bit 7 set = read) |
//! | 8–87 | arguments |
//! | 88 | checksum: XOR of bytes 2..=87 |
//! | 89 | reserved |
//!
//! On Windows the report travels with a leading report ID 0, so buffers are
//! 91 bytes long and every offset is shifted by one.

/// Report length without the report ID.
pub const REPORT_LEN: usize = 90;
/// Buffer length including the report ID.
pub const BUFFER_LEN: usize = 91;
/// Number of argument bytes.
pub const ARGS_LEN: usize = 80;

/// Status byte of a reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    New,
    Busy,
    Success,
    Failure,
    /// No answer from the device: on a wireless receiver the mouse is asleep
    /// or out of range.
    NoResponse,
    Unsupported,
    Other(u8),
}

impl From<u8> for Status {
    fn from(b: u8) -> Self {
        match b {
            0 => Status::New,
            1 => Status::Busy,
            2 => Status::Success,
            3 => Status::Failure,
            4 => Status::NoResponse,
            5 => Status::Unsupported,
            other => Status::Other(other),
        }
    }
}

/// XOR of report bytes 2..=87 (`report` without the report ID).
pub fn checksum(report: &[u8]) -> u8 {
    report[2..88].iter().fold(0, |acc, b| acc ^ b)
}

/// Builds a request buffer (with leading report ID 0).
pub fn request(txid: u8, class: u8, id: u8, size: u8, args: &[u8]) -> [u8; BUFFER_LEN] {
    let mut buf = [0u8; BUFFER_LEN];
    buf[2] = txid;
    buf[6] = size;
    buf[7] = class;
    buf[8] = id;
    let n = args.len().min(ARGS_LEN);
    buf[9..9 + n].copy_from_slice(&args[..n]);
    buf[89] = checksum(&buf[1..]);
    buf
}

/// A decoded reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: Status,
    pub txid: u8,
    pub size: u8,
    pub class: u8,
    pub id: u8,
    pub args: Vec<u8>,
}

/// Decodes a reply buffer (with leading report ID). `None` if it is too
/// short or the checksum does not match.
pub fn parse(buf: &[u8]) -> Option<Reply> {
    let r = buf.get(1..BUFFER_LEN)?;
    if checksum(r) != r[88] {
        return None;
    }
    Some(Reply {
        status: r[0].into(),
        txid: r[1],
        size: r[5],
        class: r[6],
        id: r[7],
        args: r[8..88].to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_layout_and_checksum() {
        let req = request(0x1F, 0x07, 0x80, 0x02, &[]);
        assert_eq!(req.len(), 91);
        assert_eq!(&req[..9], &[0, 0, 0x1F, 0, 0, 0, 0x02, 0x07, 0x80]);
        // XOR of size, class and ID.
        assert_eq!(req[89], 0x02 ^ 0x07 ^ 0x80);
    }

    #[test]
    fn parses_replies_and_rejects_bad_checksums() {
        let mut reply = request(0x1F, 0x07, 0x80, 0x02, &[0x00, 0xC8]);
        reply[1] = 2; // status: success
        let parsed = parse(&reply).unwrap();
        assert_eq!(parsed.status, Status::Success);
        assert_eq!((parsed.class, parsed.id), (0x07, 0x80));
        assert_eq!(parsed.args[1], 0xC8);
        reply[50] ^= 0xFF;
        assert!(parse(&reply).is_none());
    }
}
