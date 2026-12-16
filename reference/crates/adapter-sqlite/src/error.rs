//! Translate storage failures without exposing database paths across the port.

use demo_ports::{Error, PortErrorKind};

pub(super) const INVALID: Error = Error::new(PortErrorKind::Permanent, 101);
pub(super) const CONFLICT: Error = Error::new(PortErrorKind::Permanent, 102);
pub(super) const DENIED: Error = Error::new(PortErrorKind::Auth, 103);
pub(super) const UNSEALED: Error = Error::new(PortErrorKind::Ambiguous, 107);
pub(super) const ALREADY_SEALED: Error = Error::new(PortErrorKind::Permanent, 108);
pub(super) const UNANCHORED: Error = Error::new(PortErrorKind::Ambiguous, 109);
pub(super) const WITNESS_BEHIND: Error = Error::new(PortErrorKind::Ambiguous, 110);

pub(super) fn storage(err: &rusqlite::Error) -> Error {
    match err.sqlite_error_code() {
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => {
            Error::new(PortErrorKind::Transient, 104)
        }
        Some(rusqlite::ErrorCode::SystemIoFailure | rusqlite::ErrorCode::DiskFull) => {
            Error::new(PortErrorKind::Ambiguous, 105)
        }
        _ => INVALID,
    }
}
