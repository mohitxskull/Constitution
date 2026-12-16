//! Typed 3-part diagnostic error taxonomy for `xtask` (`[ERR-01]`, `[ERR-02]`, `[DX-01]`).

use core::fmt;

/// Category of `xtask` failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Static architecture-gate violation (`[LINT-03]`).
    GateViolation,
    /// Subprocess command failed or could not be spawned.
    CommandFailed,
    /// Invalid `xtask` CLI usage.
    Usage,
}

/// Opaque `xtask` error carrying rule ID, location/message, and exact remediation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    rule_id: &'static str,
    detail: String,
    remediation: String,
}

impl Error {
    /// Construct a typed `xtask` error with 3-part diagnostic fields.
    #[must_use]
    pub fn new(
        kind: ErrorKind,
        rule_id: &'static str,
        detail: impl Into<String>,
        remediation: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            rule_id,
            detail: detail.into(),
            remediation: remediation.into(),
        }
    }

    /// Shorthand for an architecture-gate violation.
    #[must_use]
    pub fn gate(
        rule_id: &'static str,
        detail: impl Into<String>,
        remediation: impl Into<String>,
    ) -> Self {
        Self::new(ErrorKind::GateViolation, rule_id, detail, remediation)
    }

    /// Inspect the failure category.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Inspect the violated rule identifier in gate self-tests.
    #[cfg(test)]
    #[must_use]
    pub const fn rule_id(&self) -> &'static str {
        self.rule_id
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{}] {} — remediation: {}",
            self.rule_id, self.detail, self.remediation
        )
    }
}

impl core::error::Error for Error {}
