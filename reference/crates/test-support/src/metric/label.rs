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

/// Fixed-capacity canonical label set: a series identity with no heap payload.
///
/// Labels are sorted and deduplicated into slots from index zero, so derived ordering is
/// lexicographic over one canonical sequence and derived equality is exact identity: the same
/// labels supplied in any order compare equal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct LabelSet {
    labels: [Option<Label>; LABELS_MAX],
}

impl LabelSet {
    /// Build a canonical label set from at most [`LABELS_MAX`] labels.
    ///
    /// Labels are sorted and deduplicated, so reordered or repeated inputs produce the same
    /// identity and therefore one metric series.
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
        let mut ordered = [None; LABELS_MAX];
        for (slot, label) in ordered.iter_mut().zip(labels) {
            *slot = Some(*label);
        }
        ordered.sort_unstable();
        let mut canonical = [None; LABELS_MAX];
        let mut count = 0_usize;
        for label in ordered.into_iter().flatten() {
            let repeated = canonical
                .get(count.saturating_sub(1))
                .is_some_and(|previous| *previous == Some(label));
            if repeated {
                continue;
            }
            if let Some(slot) = canonical.get_mut(count) {
                *slot = Some(label);
            }
            count = count.saturating_add(1);
        }
        Ok(Self { labels: canonical })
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
