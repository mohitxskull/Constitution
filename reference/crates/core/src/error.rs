//! Zero-macro opaque error taxonomy for `demo-core` (`L0`).

use core::fmt;

/// Categorized domain failure kind for exhaustive matching across workspace crates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Pre-allocated arena capacity reached.
    CapacityExceeded,
    /// Generational slot handle is stale or out of bounds.
    StaleHandle,
    /// Checked arithmetic overflowed or underflowed domain bounds.
    NumericOverflow,
    /// Input violated a physical or domain bound.
    BoundExceeded,
    /// State-machine edge is illegal for the current state.
    IllegalTransition,
    /// Safety policy denied the requested actuation.
    PolicyDenied,
}

/// Opaque domain error carrying structured limit metadata and 3-part diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    bound: u64,
}

impl Error {
    /// Construct a typed domain error with structured bound metadata.
    #[must_use]
    pub const fn new(kind: ErrorKind, bound: u64) -> Self {
        Self { kind, bound }
    }

    /// Inspect the failure category.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Inspect the associated domain bound or offending value.
    #[must_use]
    pub const fn bound(&self) -> u64 {
        self.bound
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            ErrorKind::CapacityExceeded => write!(
                f,
                "arena capacity exceeded (limit={}); raise startup capacity budget",
                self.bound
            ),
            ErrorKind::StaleHandle => write!(
                f,
                "stale slot handle (generation={}); re-query active entity slot",
                self.bound
            ),
            ErrorKind::NumericOverflow => write!(
                f,
                "checked arithmetic overflowed bound ({}); verify magnitude inputs",
                self.bound
            ),
            ErrorKind::BoundExceeded => write!(
                f,
                "physical or domain bound exceeded (limit={}); clamp at ingress",
                self.bound
            ),
            ErrorKind::IllegalTransition => write!(
                f,
                "illegal lifecycle transition (code={}); inspect state transition matrix",
                self.bound
            ),
            ErrorKind::PolicyDenied => write!(
                f,
                "safety policy denied command (rule={}); verify interlock and limits",
                self.bound
            ),
        }
    }
}

impl core::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_exposes_bound_and_renders_remediation() {
        let error = Error::new(ErrorKind::BoundExceeded, 10_000);
        assert_eq!(error.bound(), 10_000);
        let text = error.to_string();
        assert!(text.contains("limit=10000"), "{text}");
        assert!(text.contains("clamp at ingress"), "{text}");
    }
}
