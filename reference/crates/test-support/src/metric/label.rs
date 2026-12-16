//! Closed metric and label vocabulary with fixed-capacity label sets (`[SEC-07]`, `[SAFE-09]`).

use core::fmt;

use crate::telemetry::Severity;

/// Maximum labels carried by one series identity (`[SAFE-02]`).
pub const LABELS_MAX: usize = 2;

/// Closed metric vocabulary for the demo control loop (`[SEC-07]`).
///
/// Variants name real control-loop quantities; there is no free-form metric name and no
/// externally extensible variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Metric {
    /// One inbound engine event was fully processed.
    StepProcessed,
    /// One outbound command was shed because the outbox was full.
    OutboxDropped,
    /// One watchdog lease expired before renewal.
    LeaseExpired,
    /// One durable intent was acknowledged by storage.
    IntentPersisted,
}

impl Metric {
    /// Stable lowercase metric name used by snapshots and redacted logs.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::StepProcessed => "step_processed",
            Self::OutboxDropped => "outbox_dropped",
            Self::LeaseExpired => "lease_expired",
            Self::IntentPersisted => "intent_persisted",
        }
    }
}

/// Closed outcome vocabulary for metric labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Outcome {
    /// Observation was accepted and retained.
    Accepted,
    /// Observation was rejected at ingress.
    Rejected,
    /// Newest observation replaced an older one.
    Coalesced,
    /// Observation latched a fail-safe halt.
    Halted,
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
            Self::Coalesced => "coalesced",
            Self::Halted => "halted",
        })
    }
}

/// Bounded label vocabulary: every variant carries only `Copy` closed-enum state.
///
/// `String` cannot be a label: this enum derives [`Copy`], and `String` is not `Copy`, so a
/// variant owning one would fail to compile. Unbounded identifiers (command, account, peer,
/// path, message) are therefore impossible as labels and belong in redacted logs or spans
/// (`[SEC-07]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Label {
    /// No label: one series for the metric as a whole.
    Global,
    /// Coarse outcome class of the recorded event.
    Outcome(Outcome),
    /// Severity tier from the single crate telemetry vocabulary.
    Severity(Severity),
}

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Global => f.write_str("global"),
            Self::Outcome(outcome) => write!(f, "outcome={outcome}"),
            Self::Severity(severity) => write!(f, "severity={severity}"),
        }
    }
}

/// Fixed-capacity ordered label set: a series identity with no heap payload.
///
/// Labels fill slots from index zero, so derived ordering is lexicographic over the recorded
/// sequence and derived equality is exact identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct LabelSet {
    labels: [Option<Label>; LABELS_MAX],
}

impl LabelSet {
    /// Build a label set from at most [`LABELS_MAX`] labels.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::LabelCountExceeded`](super::ErrorKind::LabelCountExceeded) when
    /// `labels` is longer than [`LABELS_MAX`]; the rejected set allocates nothing.
    pub fn try_from_slice(labels: &[Label]) -> Result<Self, super::Error> {
        if labels.len() > LABELS_MAX {
            return Err(super::Error::new(
                super::ErrorKind::LabelCountExceeded,
                LABELS_MAX,
            ));
        }
        let mut slots = [None; LABELS_MAX];
        for (slot, label) in slots.iter_mut().zip(labels) {
            *slot = Some(*label);
        }
        Ok(Self { labels: slots })
    }

    /// Number of labels in this set.
    #[must_use]
    pub fn len(&self) -> usize {
        self.labels.iter().flatten().count()
    }

    /// Whether this series identity carries no labels.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl fmt::Display for LabelSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (position, label) in self.labels.iter().flatten().enumerate() {
            if position > 0 {
                f.write_str(",")?;
            }
            write!(f, "{label}")?;
        }
        Ok(())
    }
}
