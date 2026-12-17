//! Dev-only deterministic simulator (DST) and port contract harness.
//!
//! # Invariants
//!
//! - `[INV-DST-01]`: Identical seeds produce bit-identical outbound command sequences and
//!   canonical engine states at every step, both live and when replayed from the record.
//!
//! # Design Decisions
//!
//! - Uses a deterministic xorshift64 generator seeded explicitly by callers so any failure prints
//!   a single reproducible seed without ambient OS entropy.

mod metric;
mod simulation;
mod telemetry;

#[doc(inline)]
pub use metric::{
    Error, ErrorKind, LABELS_MAX, Label, LabelSet, Metric, MetricRegistry, Outcome, SERIES_MAX,
    Series, Snapshot,
};
#[doc(inline)]
pub use simulation::run_seeded_simulation;
#[doc(inline)]
pub use telemetry::{
    DrainSummary, EmitOutcome, OverflowPolicy, Severity, TELEMETRY_CAPACITY_MAX, TelemetryDrain,
    TelemetryProducer, TelemetryRecord, TelemetryRing,
};
