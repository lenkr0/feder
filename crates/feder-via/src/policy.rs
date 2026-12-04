//! Guard policy for VIA keyboards.

use feder_core::guard::{Access, Policy, RequestKind};

use crate::protocol::{self, REPORT_LEN, UNHANDLED};

/// Classifies VIA requests (see [`protocol::classify`]) and drops input
/// reports that do not answer Feder's last request, e.g. replies to the VIA
/// app or a lighting tool talking to the same keyboard.
#[derive(Clone, Copy, Debug, Default)]
pub struct ViaPolicy;

impl Policy for ViaPolicy {
    fn classify(&mut self, kind: RequestKind, report: &[u8]) -> Access {
        match kind {
            RequestKind::Output if report.len() == REPORT_LEN + 1 => protocol::classify(report),
            _ => Access::Forbidden,
        }
    }

    fn accept(&mut self, last_request: Option<&[u8]>, report: &[u8]) -> bool {
        match (last_request.and_then(|r| r.get(1)), report.get(1)) {
            (Some(&sent), Some(&got)) => got == sent || got == UNHANDLED,
            _ => false,
        }
    }
}

/// Policy of the configuration window: the reads of [`ViaPolicy`] plus the
/// writes of [`protocol::classify_write`], only for protocol versions whose
/// writes were tested ([`protocol::WRITES_TESTED`]).
#[derive(Clone, Copy, Debug)]
pub struct ViaWritePolicy {
    version: u16,
}

impl ViaWritePolicy {
    /// `None` if writes were never tested with this protocol version.
    pub fn new(version: u16) -> Option<Self> {
        protocol::WRITES_TESTED
            .contains(&version)
            .then_some(ViaWritePolicy { version })
    }
}

impl Policy for ViaWritePolicy {
    fn classify(&mut self, kind: RequestKind, report: &[u8]) -> Access {
        match kind {
            RequestKind::Output if report.len() == REPORT_LEN + 1 => {
                protocol::classify_write(report, self.version)
            }
            _ => Access::Forbidden,
        }
    }

    fn accept(&mut self, last_request: Option<&[u8]>, report: &[u8]) -> bool {
        ViaPolicy.accept(last_request, report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{LAYER_COUNT, PROTOCOL_VERSION};

    #[test]
    fn only_full_output_reports_pass() {
        let mut p = ViaPolicy;
        let mut report = vec![0; REPORT_LEN + 1];
        report[1] = PROTOCOL_VERSION;
        assert_eq!(p.classify(RequestKind::Output, &report), Access::Read);
        assert_eq!(p.classify(RequestKind::Feature, &report), Access::Forbidden);
        assert_eq!(
            p.classify(RequestKind::Output, &report[..8]),
            Access::Forbidden
        );
    }

    #[test]
    fn foreign_replies_are_dropped() {
        let mut p = ViaPolicy;
        let sent = [0, PROTOCOL_VERSION, 0];
        assert!(p.accept(Some(&sent), &[0, PROTOCOL_VERSION, 0, 12]));
        assert!(p.accept(Some(&sent), &[0, UNHANDLED]));
        assert!(!p.accept(Some(&sent), &[0, LAYER_COUNT, 4]));
        assert!(!p.accept(None, &[0, PROTOCOL_VERSION]));
    }
}
