//! Fixed-capacity metric series table with deterministic snapshots (`[SEC-07]`, `[SAFE-04]`).

use core::fmt;

use super::error::{Error, ErrorKind};
use super::label::{Label, LabelSet, Metric};

/// Hard cap on distinct series retained by one registry (`[SEC-07]`, `[SAFE-02]`).
pub const SERIES_MAX: usize = 16;

const _: () = assert!(SERIES_MAX > 0, "a registry must retain at least one series");

/// One aggregated metric series: bounded identity plus a monotonic count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Series {
    metric: Metric,
    labels: LabelSet,
    count: u64,
}

impl Series {
    /// Start a newly created series at one observation.
    const fn new(metric: Metric, labels: LabelSet) -> Self {
        Self {
            metric,
            labels,
            count: 1,
        }
    }

    /// Metric this series aggregates.
    #[must_use]
    pub const fn metric(&self) -> Metric {
        self.metric
    }

    /// Bounded label identity of this series.
    #[must_use]
    pub const fn labels(&self) -> LabelSet {
        self.labels
    }

    /// Monotonic saturating observation count.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.count
    }
}

impl fmt::Display for Series {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "metric={} labels={} count={}",
            self.metric.name(),
            self.labels,
            self.count
        )
    }
}

/// Deterministic sorted view of registry series for tests and redacted logging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    series: [Option<Series>; SERIES_MAX],
}

impl Snapshot {
    /// Iterate captured series in ascending `(metric, labels)` order.
    pub fn iter(&self) -> impl Iterator<Item = &Series> + '_ {
        self.series.iter().flatten()
    }

    /// Number of captured series.
    #[must_use]
    pub fn len(&self) -> usize {
        self.series.iter().flatten().count()
    }

    /// Whether no series was captured.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<'a> IntoIterator for &'a Snapshot {
    type Item = &'a Series;
    type IntoIter = core::iter::Flatten<core::slice::Iter<'a, Option<Series>>>;

    fn into_iter(self) -> Self::IntoIter {
        self.series.iter().flatten()
    }
}

impl fmt::Display for Snapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for series in self {
            writeln!(f, "{series}")?;
        }
        Ok(())
    }
}

/// Fixed-capacity metric registry.
///
/// Every series slot is inline and pre-allocated at construction. Recording an existing
/// identity aggregates in place; recording a new identity uses the next free slot or fails
/// with a typed error while incrementing the exact drop counter (`[SEC-07]`).
#[derive(Debug)]
pub struct MetricRegistry {
    series: [Option<Series>; SERIES_MAX],
    dropped: u64,
}

impl MetricRegistry {
    /// Create an empty registry with every series slot pre-allocated.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            series: [None; SERIES_MAX],
            dropped: 0,
        }
    }

    /// Record one observation under its bounded metric and label identity.
    ///
    /// The same identity always aggregates into one series. A new identity beyond
    /// [`SERIES_MAX`] is rejected and increments [`Self::dropped`] exactly once, keeping loss
    /// visible; an existing identity still aggregates while the table is full.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::LabelCountExceeded`] when `labels` carries more than
    /// [`LABELS_MAX`](super::LABELS_MAX) labels, or [`ErrorKind::SeriesCapacityExceeded`]
    /// when every series slot holds a different identity.
    pub fn record(&mut self, metric: Metric, labels: &[Label]) -> Result<(), Error> {
        let labels = LabelSet::try_from_slice(labels)?;
        for series in self.series.iter_mut().flatten() {
            if series.metric == metric && series.labels == labels {
                series.count = series.count.saturating_add(1);
                return Ok(());
            }
        }
        self.insert(metric, labels)
    }

    /// Exact number of new series rejected because the table was full.
    #[must_use]
    pub const fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Number of distinct series currently retained.
    #[must_use]
    pub fn series_count(&self) -> usize {
        self.series.iter().flatten().count()
    }

    /// Deterministic snapshot sorted by `(metric, labels)` for tests and redacted logging.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let mut series = self.series;
        series.sort_unstable();
        Snapshot { series }
    }

    /// Store a new identity in the first free slot or count one visible drop.
    fn insert(&mut self, metric: Metric, labels: LabelSet) -> Result<(), Error> {
        if let Some(slot) = self.series.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(Series::new(metric, labels));
            return Ok(());
        }
        self.dropped = self.dropped.saturating_add(1);
        Err(Error::new(ErrorKind::SeriesCapacityExceeded, SERIES_MAX))
    }
}

impl Default for MetricRegistry {
    fn default() -> Self {
        Self::new()
    }
}
