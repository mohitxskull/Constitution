//! Local CLI error taxonomy for `demo-migrate` (`[CLI-05]`).

use core::fmt;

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

    /// Process exit code for this category.
    #[must_use]
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::InvalidInput => 2,
            Self::Auth => 3,
            Self::Storage => 4,
            Self::Schema => 5,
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
