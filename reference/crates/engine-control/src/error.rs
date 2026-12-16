//! Zero-macro opaque error taxonomy for `demo-engine-control` (`L2b`).

use core::fmt;

/// Categorized engine failure kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Core domain validation or state transition failed.
    Domain,
    /// Outbox or port boundary rejected an emitted effect.
    OutboxFull,
    /// Safety interlock blocked the requested actuation.
    InterlockHalted,
    /// Command identifier was not found in active tracking tables.
    UnknownCommand,
    /// An existing identifier was presented with a different payload.
    IntentMismatch,
    /// Authority is absent, already taken or outside its validity interval.
    AuthorityDenied,
}

/// Opaque engine error with structured diagnostic code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    detail: u64,
}

/// Maximum size of one engine error in bytes (`[MEM-09]`).
const ERROR_BYTES_MAX: usize = 16;
const _: () = assert!(
    core::mem::size_of::<Error>() <= ERROR_BYTES_MAX,
    "engine Error exceeds its documented size budget"
);

impl Error {
    /// Construct a typed engine error.
    #[must_use]
    pub const fn new(kind: ErrorKind, detail: u64) -> Self {
        Self { kind, detail }
    }

    /// Inspect the failure category.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }
}

impl From<demo_core::Error> for Error {
    fn from(value: demo_core::Error) -> Self {
        Self::new(ErrorKind::Domain, value.bound())
    }
}

impl From<demo_ports::Error> for Error {
    fn from(value: demo_ports::Error) -> Self {
        Self::new(ErrorKind::OutboxFull, u64::from(value.code()))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "control engine error (kind={:?}, detail={}); inspect interlock and command state",
            self.kind, self.detail
        )
    }
}

impl core::error::Error for Error {}
