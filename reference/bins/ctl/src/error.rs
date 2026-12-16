//! Typed CLI error taxonomy for `demo-ctl` (`L3`).

use core::fmt;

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
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{}] {} (remediation: {})",
            self.code, self.message, self.remediation
        )
    }
}

impl core::error::Error for Error {}
