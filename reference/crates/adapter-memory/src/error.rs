//! Adapter error taxonomy with closed external-outcome classification (`L2a`).

use core::fmt;

use demo_ports::PortErrorKind;

/// Adapter-level failure category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Wire frame violated version, length, or trailing-byte constraints.
    MalformedFrame,
    /// Underlying storage or transport capacity reached.
    CapacityExceeded,
    /// Domain value inside frame failed validation.
    InvalidPayload,
}

/// Opaque adapter error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    detail: u32,
}

impl Error {
    /// Construct a typed adapter error.
    #[must_use]
    pub const fn new(kind: ErrorKind, detail: u32) -> Self {
        Self { kind, detail }
    }

    /// Inspect the failure category.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Map an external status code into the closed [`PortErrorKind`] taxonomy.
    #[must_use]
    pub const fn classify_status_code(status_code: u16) -> PortErrorKind {
        match status_code {
            401 | 403 => PortErrorKind::Auth,
            429 => PortErrorKind::RateLimit,
            500 | 502 | 503 | 504 => PortErrorKind::Transient,
            400 | 404 | 422 => PortErrorKind::Permanent,
            _ => PortErrorKind::Ambiguous,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "adapter failure (kind={:?}, detail={}); check wire framing and capacity",
            self.kind, self.detail
        )
    }
}

impl core::error::Error for Error {}
