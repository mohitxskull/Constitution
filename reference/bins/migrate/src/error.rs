//! Local CLI error taxonomy for `demo-migrate` (`[CLI-05]`).
//!
//! # Design Decisions
//!
//! `[CLI-05]` defines one total exit-code contract for every `L3` binary, but
//! §1.2 gives each `bins/<role>` its own crate and no shared `L3` support crate
//! exists. [`ExitClass`] and [`Diagnostic`] are implemented per binary, marked
//! `Keep in sync with` their siblings; unused surface is omitted per `[LINT-02]`.
//! A new workspace crate would be an architecture change under §1.4, not a local
//! refactor.

use core::fmt;

// Keep in sync with bins/ctl/src/error.rs and bins/replay/src/error.rs.
/// Non-zero process outcome contract shared by every `L3` binary (`[CLI-05]`).
///
/// Success is `ExitCode::SUCCESS`; release `assert!` bugs fail-stop via `SIGABRT`
/// (134), so neither is a returned class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitClass {
    /// 2: invalid command line, configuration or operator input.
    InvalidInput,
    /// 3: authentication or policy denial.
    Denied,
    /// 4: transport, storage or hardware connectivity failure.
    Unavailable,
    /// 5: operational interlock, domain or integrity halt.
    Halted,
}

impl ExitClass {
    /// Numeric process exit code prescribed by `[CLI-05]`.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::InvalidInput => 2,
            Self::Denied => 3,
            Self::Unavailable => 4,
            Self::Halted => 5,
        }
    }
}

/// One 3-part operator diagnostic bound to the exit class it must produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Diagnostic<'a> {
    /// Stable constitutional rule identifier.
    pub code: &'a str,
    /// Machine-readable failure label for the JSON envelope.
    pub kind: &'a str,
    /// What failed, including the offending value.
    pub message: &'a str,
    /// Exact corrective action for the operator.
    pub remediation: &'a str,
    /// Process exit class from the `[CLI-05]` contract.
    pub class: ExitClass,
}

impl<'a> Diagnostic<'a> {
    /// Bind one 3-part diagnostic to its exit class.
    #[must_use]
    pub const fn new(
        code: &'a str,
        kind: &'a str,
        message: &'a str,
        remediation: &'a str,
        class: ExitClass,
    ) -> Self {
        Self {
            code,
            kind,
            message,
            remediation,
            class,
        }
    }

    /// Authentication or policy denial (exit 3).
    #[must_use]
    pub const fn denied(
        code: &'a str,
        kind: &'a str,
        message: &'a str,
        remediation: &'a str,
    ) -> Self {
        Self::new(code, kind, message, remediation, ExitClass::Denied)
    }

    /// Operational interlock, domain or integrity halt (exit 5).
    #[must_use]
    pub const fn halted(
        code: &'a str,
        kind: &'a str,
        message: &'a str,
        remediation: &'a str,
    ) -> Self {
        Self::new(code, kind, message, remediation, ExitClass::Halted)
    }
}

/// Failure category mapped to the total exit-code contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Invalid command line or configuration (exit 2).
    InvalidInput,
    /// Missing or unsafe audit key custody (exit 3).
    Auth,
    /// Storage or transport failure (exit 4).
    Storage,
    /// Schema, checksum or backup mismatch (exit 5).
    Schema,
}

impl ErrorKind {
    /// Machine-readable label for diagnostics.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::InvalidInput => "InvalidInput",
            Self::Auth => "Auth",
            Self::Storage => "Storage",
            Self::Schema => "SchemaRejected",
        }
    }

    /// `[CLI-05]` exit class for this failure category.
    #[must_use]
    pub const fn class(self) -> ExitClass {
        match self {
            Self::InvalidInput => ExitClass::InvalidInput,
            Self::Auth => ExitClass::Denied,
            Self::Storage => ExitClass::Unavailable,
            Self::Schema => ExitClass::Halted,
        }
    }
}

/// Opaque diagnostic carrying rule code, failure message and remediation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    code: &'static str,
    message: String,
    remediation: &'static str,
}

impl Error {
    /// Construct a typed diagnostic.
    #[must_use]
    pub fn new(
        kind: ErrorKind,
        code: &'static str,
        message: impl Into<String>,
        remediation: &'static str,
    ) -> Self {
        Self {
            kind,
            code,
            message: message.into(),
            remediation,
        }
    }

    /// Inspect the failure category.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Stable rule identifier.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        self.code
    }

    /// Human-readable failure detail.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Exact corrective action.
    #[must_use]
    pub const fn remediation(&self) -> &'static str {
        self.remediation
    }

    /// Borrow this error as a renderable diagnostic carrying its exit class.
    #[must_use]
    pub fn diagnostic(&self) -> Diagnostic<'_> {
        Diagnostic::new(
            self.code(),
            self.kind().label(),
            self.message(),
            self.remediation(),
            self.kind().class(),
        )
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{}] {} (remediation: {})",
            self.code(),
            self.message(),
            self.remediation()
        )
    }
}

impl core::error::Error for Error {}
