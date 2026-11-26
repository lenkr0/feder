//! The read-only guard. The daemon and `feder-probe` reach devices only
//! through [`ReadOnly`], which asks a protocol-specific [`Policy`] about every
//! request *before* it is sent and refuses everything that is not a known read.

use std::fmt;
use std::time::{Duration, Instant};

use crate::transport::{HidInfo, HidTransport};
use crate::{Error, Result};

/// How a request affects the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Only reads state.
    Read,
    /// Only reads, but returns unique identifiers (serial numbers). Allowed
    /// only when explicitly enabled; never used by the probe.
    Sensitive,
    /// Changes device state.
    Write,
    /// Never sent by Feder (firmware update, factory reset, power off …).
    Forbidden,
}

/// Which kind of report a request uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestKind {
    Output,
    Feature,
}

/// Protocol knowledge for the guard.
pub trait Policy: Send + fmt::Debug {
    /// Classifies a request before it is sent.
    fn classify(&mut self, kind: RequestKind, report: &[u8]) -> Access;

    /// Called for every input report. Returning `false` drops the report,
    /// e.g. replies to other applications talking to the same device.
    fn accept(&mut self, _last_request: Option<&[u8]>, _report: &[u8]) -> bool {
        true
    }
}

/// Wraps a transport and lets only [`Access::Read`] requests through.
#[derive(Debug)]
pub struct ReadOnly<T> {
    inner: T,
    policy: Box<dyn Policy>,
    allow_sensitive: bool,
    last_request: Option<Vec<u8>>,
}

impl<T: HidTransport> ReadOnly<T> {
    pub fn new(inner: T, policy: Box<dyn Policy>) -> Self {
        ReadOnly {
            inner,
            policy,
            allow_sensitive: false,
            last_request: None,
        }
    }

    /// Also allows [`Access::Sensitive`] requests (never for captures).
    pub fn allow_sensitive(mut self, allow: bool) -> Self {
        self.allow_sensitive = allow;
        self
    }

    pub fn into_inner(self) -> T {
        self.inner
    }

    fn check(&mut self, kind: RequestKind, report: &[u8]) -> Result<()> {
        match self.policy.classify(kind, report) {
            Access::Read => Ok(()),
            Access::Sensitive if self.allow_sensitive => Ok(()),
            access => Err(Error::Refused(format!(
                "{access:?} request blocked by the read-only guard: {}",
                hex(report)
            ))),
        }
    }
}

impl<T: HidTransport> HidTransport for ReadOnly<T> {
    fn info(&self) -> &HidInfo {
        self.inner.info()
    }

    fn write_output(&mut self, report: &[u8]) -> Result<()> {
        self.check(RequestKind::Output, report)?;
        self.inner.write_output(report)?;
        self.last_request = Some(report.to_vec());
        Ok(())
    }

    fn read_input(&mut self, buf: &mut [u8], timeout: Duration) -> Result<Option<usize>> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Some(n) = self.inner.read_input(buf, left)? else {
                return Ok(None);
            };
            if self.policy.accept(self.last_request.as_deref(), &buf[..n]) {
                return Ok(Some(n));
            }
            if left.is_zero() {
                return Ok(None);
            }
        }
    }

    fn set_feature(&mut self, report: &[u8]) -> Result<()> {
        self.check(RequestKind::Feature, report)?;
        self.inner.set_feature(report)?;
        self.last_request = Some(report.to_vec());
        Ok(())
    }

    fn get_feature(&mut self, buf: &mut [u8]) -> Result<usize> {
        // Reading a feature report never changes device state.
        self.inner.get_feature(buf)
    }
}

/// Formats bytes as upper-case hex separated by spaces.
pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::{Capture, Replay};

    /// Allows reports starting with 0x01, drops input reports starting with 0xEE.
    #[derive(Debug)]
    struct TestPolicy;

    impl Policy for TestPolicy {
        fn classify(&mut self, _: RequestKind, report: &[u8]) -> Access {
            match report.first() {
                Some(0x01) => Access::Read,
                Some(0x02) => Access::Sensitive,
                Some(0xFF) => Access::Forbidden,
                _ => Access::Write,
            }
        }

        fn accept(&mut self, _: Option<&[u8]>, report: &[u8]) -> bool {
            report.first() != Some(&0xEE)
        }
    }

    const CAPTURE: &str = "feder-capture 1\n\
        vid = \"046D\"\npid = \"C547\"\ncollections = \"FF00:0001/3/3/0\"\n---\n\
        w 01 00 00\nr EE 00 00\nr 01 AA BB\n";

    #[test]
    fn reads_pass_and_foreign_replies_are_dropped() {
        let replay = Replay::new(&Capture::parse(CAPTURE).unwrap()).unwrap();
        let mut guard = ReadOnly::new(replay, Box::new(TestPolicy));
        guard.write_output(&[0x01, 0, 0]).unwrap();
        let mut buf = [0u8; 3];
        let n = guard
            .read_input(&mut buf, Duration::from_millis(10))
            .unwrap();
        assert_eq!(n, Some(3));
        assert_eq!(buf, [0x01, 0xAA, 0xBB]);
    }

    #[test]
    fn writes_and_sensitive_requests_are_refused() {
        let replay = Replay::new(&Capture::parse(CAPTURE).unwrap()).unwrap();
        let mut guard = ReadOnly::new(replay, Box::new(TestPolicy));
        for report in [[0x03u8, 0, 0], [0x02, 0, 0], [0xFF, 0, 0]] {
            let err = guard.write_output(&report).unwrap_err();
            assert!(matches!(err, Error::Refused(_)), "{report:?}");
        }
        assert!(matches!(
            guard.set_feature(&[0x03, 0, 0]),
            Err(Error::Refused(_))
        ));
    }
}
