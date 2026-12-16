//! Closed port error taxonomy for `demo-ports` (`L1`).

use core::fmt;

/// Exhaustive external outcome classification across all adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortErrorKind {
    /// Authentication or authorization failure.
    Auth,
    /// Upstream rate limit reached.
    RateLimit,
    /// Temporary transport or resource fault.
    Transient,
    /// Non-retryable permanent rejection.
    Permanent,
    /// Outcome unknown; requires authoritative reconciliation before any retry.
    Ambiguous,
}

/// Opaque port boundary error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: PortErrorKind,
    code: u32,
}

impl Error {
    /// Construct a typed port error.
    #[must_use]
    pub const fn new(kind: PortErrorKind, code: u32) -> Self {
        Self { kind, code }
    }

    /// Inspect the closed external outcome category.
    #[must_use]
    pub const fn kind(&self) -> PortErrorKind {
        self.kind
    }

    /// Inspect the external numeric status or diagnostic code.
    #[must_use]
    pub const fn code(&self) -> u32 {
        self.code
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "port operation failed (kind={:?}, code={}); consult adapter diagnostics",
            self.kind, self.code
        )
    }
}

impl core::error::Error for Error {}
