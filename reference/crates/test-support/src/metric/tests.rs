//! `[INV-METRIC-01..03]` Bounded cardinality, exact aggregation and deterministic snapshots.

use super::*;
use crate::telemetry::Severity;

fn all_metrics() -> [Metric; 4] {
    [
        Metric::StepProcessed,
        Metric::OutboxDropped,
        Metric::LeaseExpired,
        Metric::IntentPersisted,
    ]
}

fn all_labels() -> [Label; 8] {
    [
        Label::Global,
        Label::Outcome(Outcome::Accepted),
        Label::Outcome(Outcome::Rejected),
        Label::Outcome(Outcome::Coalesced),
        Label::Outcome(Outcome::Halted),
        Label::Severity(Severity::Info),
        Label::Severity(Severity::Warning),
        Label::Severity(Severity::Fault),
    ]
}

/// Strictly ordered label pairs: the canonical two-label identities of the closed vocabulary.
fn ordered_label_pairs() -> Vec<[Label; 2]> {
    let mut pairs = Vec::new();
    for first in all_labels() {
        for second in all_labels() {
            if first >= second {
                continue;
            }
            pairs.push([first, second]);
        }
    }
    pairs
}

/// Every distinct `(metric, label set)` identity the closed vocabulary can produce.
///
/// Enumerates canonical sets only: single labels plus strictly ordered pairs, so no two
/// entries collapse to the same identity after label canonicalization.
fn distinct_series() -> Vec<(Metric, Vec<Label>)> {
    let mut distinct = Vec::new();
    for metric in all_metrics() {
        distinct.push((metric, Vec::new()));
        for label in all_labels() {
            distinct.push((metric, vec![label]));
        }
        for pair in ordered_label_pairs() {
            distinct.push((metric, pair.to_vec()));
        }
    }
    distinct
}

/// [INV-METRIC-01] Repeated observations of one identity aggregate into one series.
#[test]
fn same_series_aggregates() {
    let mut registry = MetricRegistry::new();
    let labels = [Label::Outcome(Outcome::Accepted)];
    for _observation in 0..3 {
        registry
            .record(Metric::StepProcessed, &labels)
            .expect("series has capacity");
    }
    let snapshot = registry.snapshot();
    assert_eq!(snapshot.len(), 1);
    let series = snapshot.iter().next().expect("one retained series");
    assert_eq!(series.metric(), Metric::StepProcessed);
    assert_eq!(
        series.labels(),
        LabelSet::try_from_slice(&labels).expect("bounded labels")
    );
    assert_eq!(series.count(), 3);
    assert_eq!(registry.dropped(), 0);
}

/// [INV-METRIC-01] Distinct bounded labels are distinct series, never one merged bucket.
#[test]
fn distinct_bounded_labels_are_distinct_series() {
    let mut registry = MetricRegistry::new();
    let identities = [
        (Metric::StepProcessed, Vec::new()),
        (Metric::StepProcessed, vec![Label::Global]),
        (
            Metric::StepProcessed,
            vec![Label::Outcome(Outcome::Accepted)],
        ),
        (Metric::OutboxDropped, Vec::new()),
    ];
    for (metric, labels) in &identities {
        registry
            .record(*metric, labels)
            .expect("series has capacity");
    }
    assert_eq!(registry.series_count(), identities.len());
    for series in registry.snapshot().iter() {
        assert_eq!(series.count(), 1);
    }
    assert_eq!(registry.dropped(), 0);
}

/// [INV-METRIC-03] [HAZ-METRIC-01] Exceeding `SERIES_MAX` fails typed and counts every drop.
#[test]
fn series_overflow_is_typed_and_counted() {
    let mut registry = MetricRegistry::new();
    let candidates = distinct_series();
    for (metric, labels) in candidates.iter().take(SERIES_MAX) {
        registry
            .record(*metric, labels)
            .expect("capacity available");
    }
    assert_eq!(registry.series_count(), SERIES_MAX);
    let (metric, labels) = candidates
        .get(SERIES_MAX)
        .expect("one candidate beyond the bound");
    let error = registry
        .record(*metric, labels)
        .expect_err("a full table rejects a new series");
    assert_eq!(error.kind(), ErrorKind::SeriesCapacityExceeded);
    assert_eq!(error.limit(), SERIES_MAX);
    assert_eq!(registry.dropped(), 1);

    assert!(registry.record(*metric, labels).is_err());
    assert_eq!(registry.dropped(), 2);

    let (existing_metric, existing_labels) = candidates.first().expect("first candidate");
    registry
        .record(*existing_metric, existing_labels)
        .expect("an existing series still aggregates while full");
    assert_eq!(registry.dropped(), 2);
    assert_eq!(registry.snapshot().len(), SERIES_MAX);
}

/// [INV-METRIC-01] Snapshot order is deterministic and sorted regardless of record order.
#[test]
fn snapshot_order_is_deterministic() {
    let candidates = distinct_series();
    let mut forward = MetricRegistry::new();
    let mut reverse = MetricRegistry::new();
    for (metric, labels) in candidates.iter().take(SERIES_MAX) {
        forward
            .record(*metric, labels)
            .expect("series has capacity");
    }
    for (metric, labels) in candidates.iter().take(SERIES_MAX).rev() {
        reverse
            .record(*metric, labels)
            .expect("series has capacity");
    }
    let first = forward.snapshot();
    assert_eq!(
        first,
        forward.snapshot(),
        "repeated snapshots are identical"
    );
    assert_eq!(
        first,
        reverse.snapshot(),
        "record order never changes snapshot order"
    );
    let keys: Vec<(Metric, LabelSet)> = first
        .iter()
        .map(|series| (series.metric(), series.labels()))
        .collect();
    assert!(keys.is_sorted(), "snapshot is sorted by identity");
    let rendered = first.to_string();
    assert_eq!(rendered.lines().count(), SERIES_MAX);
    assert!(
        rendered
            .lines()
            .next()
            .is_some_and(|line| line.starts_with("metric=")),
        "each line starts with the metric name"
    );
}

/// [INV-METRIC-02] Cardinality stays bounded under a flood of every possible label set.
#[test]
fn cardinality_stays_bounded_under_flood() {
    let mut registry = MetricRegistry::new();
    let candidates = distinct_series();
    for (index, (metric, labels)) in candidates.iter().enumerate() {
        assert_eq!(
            registry.record(*metric, labels).is_ok(),
            index < SERIES_MAX,
            "observation {index}"
        );
    }
    assert_eq!(registry.series_count(), SERIES_MAX);
    assert_eq!(registry.snapshot().len(), SERIES_MAX);
    let expected_drops =
        u64::try_from(candidates.len().saturating_sub(SERIES_MAX)).expect("drop count fits u64");
    assert_eq!(registry.dropped(), expected_drops);
}

/// [INV-METRIC-02] A label set beyond `LABELS_MAX` is rejected without counting a series drop.
#[test]
fn label_set_is_bounded() {
    let too_many = [Label::Global, Label::Global, Label::Global];
    let error = LabelSet::try_from_slice(&too_many).expect_err("three labels exceed the bound");
    assert_eq!(error.kind(), ErrorKind::LabelCountExceeded);
    assert_eq!(error.limit(), LABELS_MAX);

    let mut registry = MetricRegistry::new();
    assert!(registry.record(Metric::StepProcessed, &too_many).is_err());
    assert_eq!(registry.series_count(), 0);
    assert_eq!(registry.dropped(), 0);
    assert!(
        LabelSet::try_from_slice(&[Label::Global, Label::Outcome(Outcome::Halted)]).is_ok(),
        "the bound itself is accepted"
    );
}

/// [INV-METRIC-02] `Label: Copy` is the compile-time proof that `String` cannot be a label.
///
/// `String` is not `Copy`, so adding it to any [`Label`] variant fails to compile. The
/// exhaustive match keeps the closed inventory honest and the size assertion keeps labels
/// scalar.
#[test]
fn string_cannot_be_a_label() {
    fn require_copy<T: Copy>() {}
    require_copy::<Label>();
    assert!(core::mem::size_of::<Label>() <= 2);
    let inventory = all_labels();
    for label in inventory {
        let rendered = match label {
            Label::Global => "global".to_owned(),
            Label::Outcome(outcome) => format!("outcome={outcome}"),
            Label::Severity(severity) => format!("severity={severity}"),
        };
        assert_ne!(rendered, "");
    }
}

/// [INV-METRIC-01] Equal label sets share one canonical identity regardless of input order.
#[test]
fn label_set_canonicalizes_order_and_duplicates() {
    let outcome = Label::Outcome(Outcome::Accepted);
    let severity = Label::Severity(Severity::Fault);
    let forward = LabelSet::try_from_slice(&[outcome, severity]).expect("bounded labels");
    let reverse = LabelSet::try_from_slice(&[severity, outcome]).expect("bounded labels");
    assert_eq!(forward, reverse);
    assert_eq!(forward.to_string(), "outcome=accepted,severity=fault");
    assert_eq!(reverse.to_string(), forward.to_string());

    let duplicated = LabelSet::try_from_slice(&[Label::Global, Label::Global])
        .expect("two labels are within the bound");
    let single = LabelSet::try_from_slice(&[Label::Global]).expect("bounded labels");
    assert_eq!(duplicated, single);
    assert_eq!(duplicated.len(), 1);
}

/// [INV-METRIC-02] [HAZ-METRIC-01] Reordered label sets cannot exhaust `SERIES_MAX` as new
/// series: the same identities supplied in reverse order aggregate instead of dropping.
#[test]
fn reordered_label_sets_do_not_exhaust_series_capacity() {
    let mut identities = Vec::new();
    for first in all_labels() {
        for second in all_labels() {
            if first < second {
                identities.push(vec![first, second]);
            }
        }
    }
    identities.truncate(SERIES_MAX);
    assert_eq!(identities.len(), SERIES_MAX);

    let mut registry = MetricRegistry::new();
    for labels in &identities {
        registry
            .record(Metric::StepProcessed, labels)
            .expect("series has capacity");
    }
    assert_eq!(registry.series_count(), SERIES_MAX);

    for labels in &identities {
        let mut reversed = labels.clone();
        reversed.reverse();
        registry
            .record(Metric::StepProcessed, &reversed)
            .expect("a reordered identity aggregates into its canonical series");
    }
    assert_eq!(registry.series_count(), SERIES_MAX);
    assert_eq!(
        registry.dropped(),
        0,
        "no reordered identity consumes a slot"
    );
    for series in registry.snapshot().iter() {
        assert_eq!(
            series.count(),
            2,
            "each identity aggregates exactly once more"
        );
    }
}

/// A default registry is empty and reports no loss.
#[test]
fn default_registry_is_empty() {
    let registry = MetricRegistry::default();
    assert_eq!(registry.series_count(), 0);
    assert_eq!(registry.dropped(), 0);
    assert_eq!(registry.snapshot().iter().count(), 0);
}
