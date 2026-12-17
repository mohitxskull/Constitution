//! Fixed-size telemetry record and severity vocabulary (`[SEC-06]`).

use core::fmt;

/// Severity of one telemetry record, ordered from informational to fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Routine progress or state transition.
    Info,
    /// Degraded behavior that still makes progress.
    Warning,
    /// Fault that requires operator or fail-safe attention.
    Fault,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Fault => "fault",
        })
    }
}

/// Pre-sized telemetry record: four scalar fields, `Copy`, and no heap payload.
///
/// Producers build records without formatting or allocating; only the cold drain renders
/// them (`[SEC-06]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TelemetryRecord {
    severity: Severity,
    code: u16,
    value: u64,
    sequence: u64,
}

// Records stay inside one 24-byte scalar block so a full ring has a fixed memory budget.
const _: () = assert!(core::mem::size_of::<TelemetryRecord>() <= 24);

impl TelemetryRecord {
    /// Build a record; `TelemetryProducer::emit` stamps `sequence` monotonically on admission.
    #[must_use]
    pub const fn new(severity: Severity, code: u16, value: u64, sequence: u64) -> Self {
        Self {
            severity,
            code,
            value,
            sequence,
        }
    }

    /// Severity classification.
    #[must_use]
    pub const fn severity(&self) -> Severity {
        self.severity
    }

    /// Bounded enumerated event code (`[SEC-07]`).
    #[must_use]
    pub const fn code(&self) -> u16 {
        self.code
    }

    /// Scalar payload: a count, gauge or unit value, never an identifier.
    #[must_use]
    pub const fn value(&self) -> u64 {
        self.value
    }

    /// Monotonic admission stamp; gaps reveal records shed before retention.
    #[must_use]
    pub const fn sequence(&self) -> u64 {
        self.sequence
    }
}

impl fmt::Display for TelemetryRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "severity={} code={} value={} sequence={}",
            self.severity, self.code, self.value, self.sequence
        )
    }
}
