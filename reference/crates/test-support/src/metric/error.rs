//! Metric-registry failure taxonomy (`[ERR-01]`, `[SEC-07]`).

use core::fmt;

/// Failure category for exhaustive metric-registry matching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The fixed series table already holds the maximum number of distinct series.
    ///
    /// The bound is [`SERIES_MAX`](super::SERIES_MAX).
    SeriesCapacityExceeded,
    /// One label set carried more labels than the fixed label bound.
    ///
    /// The bound is [`LABELS_MAX`](super::LABELS_MAX).
    LabelCountExceeded,
}

/// Opaque metric-registry error carrying the bound that rejected the observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    limit: usize,
}

impl Error {
    /// Construct a typed metric error with the bound that rejected the observation.
    #[must_use]
    pub const fn new(kind: ErrorKind, limit: usize) -> Self {
        Self { kind, limit }
    }

    /// Inspect the failure category.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Inspect the bound that rejected the observation.
    #[must_use]
    pub const fn limit(&self) -> usize {
        self.limit
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            ErrorKind::SeriesCapacityExceeded => write!(
                f,
                "metric series table is full (limit={}); [SEC-07] requires bounded \
                 cardinality: aggregate labels or raise the reviewed SERIES_MAX budget",
                self.limit
            ),
            ErrorKind::LabelCountExceeded => write!(
                f,
                "metric label set exceeds its bound (limit={}); [SEC-07] forbids unbounded \
                 label state: pass fewer closed-enum labels",
                self.limit
            ),
        }
    }
}

impl core::error::Error for Error {}
