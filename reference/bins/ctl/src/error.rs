//! Typed CLI error taxonomy for `demo-ctl` (`L3`).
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

// Keep in sync with bins/migrate/src/error.rs and bins/replay/src/error.rs.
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
    /// Bind one 3-part diagnostic to its `[CLI-05]` exit class.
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

    /// Invalid command line or configuration (exit 2).
    #[must_use]
    pub const fn invalid_input(
        code: &'a str,
        kind: &'a str,
        message: &'a str,
        remediation: &'a str,
    ) -> Self {
        Self::new(code, kind, message, remediation, ExitClass::InvalidInput)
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

    /// Transport, storage or hardware connectivity failure (exit 4).
    #[must_use]
    pub const fn unavailable(
        code: &'a str,
        kind: &'a str,
        message: &'a str,
        remediation: &'a str,
    ) -> Self {
        Self::new(code, kind, message, remediation, ExitClass::Unavailable)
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

/// Categorized CLI failure kind mapping to the total exit-code contract (`[CLI-05]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Invalid CLI arguments or startup configuration (exit code 2).
    InvalidInput,
    /// Authentication or confirmation token error (exit code 3).
    Auth,
    /// Operational startup or interlock failure (exit code 5).
    Operational,
}

impl ErrorKind {
    /// Machine-readable label for diagnostics.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::InvalidInput => "InvalidInput",
            Self::Auth => "Auth",
            Self::Operational => "Operational",
        }
    }

    /// `[CLI-05]` exit class for this failure category.
    #[must_use]
    pub const fn class(self) -> ExitClass {
        match self {
            Self::InvalidInput => ExitClass::InvalidInput,
            Self::Auth => ExitClass::Denied,
            Self::Operational => ExitClass::Halted,
        }
    }
}

/// Opaque CLI error carrying rule code, failure message, and actionable remediation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    code: &'static str,
    message: String,
    remediation: &'static str,
}

impl Error {
    /// Construct a typed CLI error with 3-part diagnostic fields.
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

    /// Inspect the constitutional rule code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        self.code
    }

    /// Inspect the human-readable failure message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Inspect the actionable remediation instruction.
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
