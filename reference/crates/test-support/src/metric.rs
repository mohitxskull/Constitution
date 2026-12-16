//! Bounded metric registry: closed label vocabulary, fixed series storage, exact drops
//! (`[SEC-07]`).
//!
//! # Glossary
//!
//! - **Metric**: a closed [`Metric`] variant naming one measured demo control-loop quantity.
//! - **Label**: one bounded [`Label`] value; every variant carries only `Copy` closed-enum
//!   state, never an identifier.
//! - **Series**: one aggregated `(metric, label set)` bucket with a monotonic count.
//! - **Registry**: the fixed-capacity [`MetricRegistry`] owning every retained series.
//! - **Drop**: a new series rejected because the registry already holds [`SERIES_MAX`]
//!   series; every drop increments the exact counter.
//!
//! # Invariants
//!
//! - `[INV-METRIC-01]`: Series identity is exactly `(Metric, LabelSet)`: equal identities
//!   aggregate into one series and distinct identities never share a slot.
//! - `[INV-METRIC-02]`: A registry retains at most [`SERIES_MAX`] series and a [`LabelSet`]
//!   carries at most [`LABELS_MAX`] labels, so cardinality is bounded by construction.
//! - `[INV-METRIC-03]`: Every rejected new series increments [`MetricRegistry::dropped`]
//!   exactly once; rejected observations are never silent.
//! - `[HAZ-METRIC-01]`: A label flood exhausts the series table; bounded by
//!   `[INV-METRIC-02]` and kept visible by `[INV-METRIC-03]` (`[HAZ-METRIC-01]`).
//!
//! # Threat Model
//!
//! Assets: fixed metric memory and the operator's ability to see loss. An attacker who
//! controls event volume can only choose among the closed [`Label`] variants, so it can fill
//! the table but never allocate per observation or grow memory. The trust boundary is
//! [`MetricRegistry::record`] ingress: labels are values, never strings, so attacker text
//! cannot reach storage. Mitigations: [`SERIES_MAX`] caps memory and the exact drop counter
//! keeps saturation observable.
//!
//! Field classification (`[SEC-02]`): metric names and label spellings are `internal` closed
//! enum text; series counts and drop counts are `internal` scalars. No field is `secret`,
//! `sensitive`, or derived from an unbounded identifier.
//!
//! # Resource Budget
//!
//! - Memory: [`SERIES_MAX`] inline [`Series`] slots, each a metric enum, a [`LabelSet`] of
//!   [`LABELS_MAX`] optional labels, and one `u64` count; no heap allocation on any path.
//! - CPU: [`MetricRegistry::record`] scans at most [`SERIES_MAX`] slots; a snapshot sorts the
//!   same fixed array in place.
//!
//! # Design Decisions
//!
//! - The registry is a sorted-on-snapshot fixed array, not a map: `[SAFE-04]` forbids
//!   `HashMap`/`HashSet`, and a linearly scanned array of at most [`SERIES_MAX`] entries keeps
//!   iteration deterministic without a `BTreeMap` allocation per series.
//! - [`Label`] is a closed enum over closed enums rather than a `String` key. Rejected
//!   alternative: stringly typed labels, which make cardinality unbounded and let attacker
//!   text into metric storage (`[SEC-07]`).

mod error;
mod label;
mod registry;

#[cfg(test)]
mod tests;

pub use error::{Error, ErrorKind};
pub use label::{LABELS_MAX, Label, LabelSet, Metric, Outcome};
pub use registry::{MetricRegistry, SERIES_MAX, Series, Snapshot};
