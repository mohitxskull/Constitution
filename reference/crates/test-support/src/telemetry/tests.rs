//! `[INV-TELEMETRY-01..03]` Non-blocking production, overflow taxonomy and exact accounting.

use std::sync::mpsc::sync_channel;
use std::time::Duration;

use super::{
    DrainSummary, EmitOutcome, OverflowPolicy, Severity, TELEMETRY_CAPACITY_MAX, TelemetryRecord,
    TelemetryRing,
};

fn telemetry_ring(capacity: usize, policy: OverflowPolicy) -> TelemetryRing {
    TelemetryRing::new(capacity, policy)
}

/// Drain every retained record and extract the stamped sequences from the formatted lines.
fn drain_sequences(ring: &TelemetryRing) -> (Vec<u64>, DrainSummary) {
    let mut output = String::new();
    let summary = ring.drain(&mut output).expect("string sink cannot fail");
    let sequences = output
        .lines()
        .map(|line| {
            line.rsplit_once("sequence=")
                .expect("formatted record has a sequence field")
                .1
                .parse()
                .expect("sequence is a decimal u64")
        })
        .collect();
    (sequences, summary)
}

/// [INV-TELEMETRY-01] A stalled drain never blocks the producer: production returns within
/// the watchdog window while no consumer runs.
#[test]
fn stalled_drain_never_blocks_producer() {
    let ring = telemetry_ring(1, OverflowPolicy::RejectAtIngress);
    assert!(matches!(
        ring.emit(Severity::Info, 1, 0),
        EmitOutcome::Accepted(_)
    ));
    let (done_sender, done_receiver) = sync_channel(1);
    std::thread::scope(|scope| {
        let producer = scope.spawn(move || {
            for value in 1..=64 {
                let outcome = ring.emit(Severity::Warning, 2, value);
                assert!(matches!(outcome, EmitOutcome::Rejected(_)));
            }
            done_sender.send(()).expect("signal producer completion");
            ring
        });
        done_receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("producer must return while the drain is stalled");
        let ring = producer.join().expect("producer completes without panic");
        assert_eq!(ring.dropped(), 64);
        let (sequences, summary) = drain_sequences(&ring);
        assert_eq!(sequences, [1]);
        assert_eq!(summary.drained(), 1);
        assert_eq!(summary.dropped(), 64);
    });
}

/// [INV-TELEMETRY-02] `RejectAtIngress` returns the exact rejected record and keeps the prefix.
#[test]
fn reject_at_ingress_returns_the_rejected_record() {
    let ring = telemetry_ring(2, OverflowPolicy::RejectAtIngress);
    assert_eq!(
        ring.emit(Severity::Info, 1, 10),
        EmitOutcome::Accepted(TelemetryRecord::new(Severity::Info, 1, 10, 1))
    );
    assert_eq!(
        ring.emit(Severity::Warning, 2, 11),
        EmitOutcome::Accepted(TelemetryRecord::new(Severity::Warning, 2, 11, 2))
    );
    assert_eq!(
        ring.emit(Severity::Fault, 9, 99),
        EmitOutcome::Rejected(TelemetryRecord::new(Severity::Fault, 9, 99, 3))
    );
    assert_eq!(ring.dropped(), 1);
    assert!(!ring.halted());
    let (sequences, summary) = drain_sequences(&ring);
    assert_eq!(sequences, [1, 2]);
    assert_eq!(summary.dropped(), 1);
}

/// [INV-TELEMETRY-02] `CoalesceLatest` retains the newest record and counts each eviction.
#[test]
fn coalesce_latest_retains_newest_record() {
    let ring = telemetry_ring(2, OverflowPolicy::CoalesceLatest);
    assert!(matches!(
        ring.emit(Severity::Info, 1, 10),
        EmitOutcome::Accepted(_)
    ));
    assert!(matches!(
        ring.emit(Severity::Info, 1, 11),
        EmitOutcome::Accepted(_)
    ));
    assert_eq!(
        ring.emit(Severity::Warning, 2, 12),
        EmitOutcome::Coalesced {
            retained: TelemetryRecord::new(Severity::Warning, 2, 12, 3),
            evicted: TelemetryRecord::new(Severity::Info, 1, 10, 1),
        }
    );
    assert_eq!(
        ring.emit(Severity::Warning, 2, 13),
        EmitOutcome::Coalesced {
            retained: TelemetryRecord::new(Severity::Warning, 2, 13, 4),
            evicted: TelemetryRecord::new(Severity::Info, 1, 11, 2),
        }
    );
    assert_eq!(ring.dropped(), 2);
    let (sequences, _summary) = drain_sequences(&ring);
    assert_eq!(sequences, [3, 4]);
}

/// [INV-TELEMETRY-03] `FailSafeHalt` latches the halt, returns the record and keeps the prefix.
#[test]
fn fail_safe_halt_surfaces_a_latched_halt() {
    let ring = telemetry_ring(1, OverflowPolicy::FailSafeHalt);
    assert!(matches!(
        ring.emit(Severity::Info, 1, 10),
        EmitOutcome::Accepted(_)
    ));
    assert!(!ring.halted());
    assert_eq!(
        ring.emit(Severity::Fault, 3, 30),
        EmitOutcome::Halted(TelemetryRecord::new(Severity::Fault, 3, 30, 2))
    );
    assert!(ring.halted());
    assert_eq!(ring.dropped(), 1);
    let (sequences, summary) = drain_sequences(&ring);
    assert_eq!(sequences, [1]);
    assert!(summary.halted());
    assert!(ring.halted(), "the halt latch persists after draining");
}

/// Records drain in admission order and a second drain finds the ring empty.
#[test]
fn drain_preserves_fifo_order() {
    let ring = telemetry_ring(4, OverflowPolicy::RejectAtIngress);
    for value in 10..=13 {
        assert!(matches!(
            ring.emit(Severity::Info, 1, value),
            EmitOutcome::Accepted(_)
        ));
    }
    let (sequences, summary) = drain_sequences(&ring);
    assert_eq!(sequences, [1, 2, 3, 4]);
    assert_eq!(summary.drained(), 4);
    let (again, second) = drain_sequences(&ring);
    assert_eq!(again, Vec::<u64>::new());
    assert_eq!(second.drained(), 0);
}

/// [INV-TELEMETRY-02] [HAZ-TELEMETRY-01] Every policy keeps `emitted == drained + dropped`.
#[test]
fn drop_count_is_exact_across_policies() {
    for policy in [
        OverflowPolicy::RejectAtIngress,
        OverflowPolicy::CoalesceLatest,
        OverflowPolicy::FailSafeHalt,
    ] {
        let ring = telemetry_ring(3, policy);
        for value in 1..=10 {
            let accepted = matches!(
                ring.emit(Severity::Info, 1, value),
                EmitOutcome::Accepted(_)
            );
            assert_eq!(accepted, value <= 3, "{policy:?} value {value}");
        }
        let (sequences, summary) = drain_sequences(&ring);
        assert_eq!(sequences.len(), 3, "{policy:?}");
        assert_eq!(summary.drained(), 3, "{policy:?}");
        assert_eq!(summary.dropped(), 7, "{policy:?}");
        assert_eq!(
            summary.drained().saturating_add(summary.dropped()),
            10,
            "{policy:?}"
        );
    }
}

/// [INV-TELEMETRY-02] A one-slot ring is the tightest boundary for every policy.
#[test]
fn one_slot_ring_boundary_holds_for_every_policy() {
    let reject = telemetry_ring(1, OverflowPolicy::RejectAtIngress);
    assert_eq!(reject.policy(), OverflowPolicy::RejectAtIngress);
    assert!(matches!(
        reject.emit(Severity::Info, 1, 1),
        EmitOutcome::Accepted(_)
    ));
    assert_eq!(
        reject.emit(Severity::Info, 1, 2),
        EmitOutcome::Rejected(TelemetryRecord::new(Severity::Info, 1, 2, 2))
    );
    assert_eq!(drain_sequences(&reject).0, [1]);

    let coalesce = telemetry_ring(1, OverflowPolicy::CoalesceLatest);
    assert!(matches!(
        coalesce.emit(Severity::Info, 1, 1),
        EmitOutcome::Accepted(_)
    ));
    assert_eq!(
        coalesce.emit(Severity::Info, 1, 2),
        EmitOutcome::Coalesced {
            retained: TelemetryRecord::new(Severity::Info, 1, 2, 2),
            evicted: TelemetryRecord::new(Severity::Info, 1, 1, 1),
        }
    );
    assert_eq!(drain_sequences(&coalesce).0, [2]);

    let halt = telemetry_ring(1, OverflowPolicy::FailSafeHalt);
    assert!(matches!(
        halt.emit(Severity::Info, 1, 1),
        EmitOutcome::Accepted(_)
    ));
    assert_eq!(
        halt.emit(Severity::Fault, 1, 2),
        EmitOutcome::Halted(TelemetryRecord::new(Severity::Fault, 1, 2, 2))
    );
    assert!(halt.halted());
    assert_eq!(drain_sequences(&halt).0, [1]);
}

/// A record keeps its scalar fields and renders deterministically on the cold path.
#[test]
fn record_round_trips_fields_and_display() {
    let record = TelemetryRecord::new(Severity::Warning, 42, 9, 7);
    assert_eq!(record.severity(), Severity::Warning);
    assert_eq!(record.code(), 42);
    assert_eq!(record.value(), 9);
    assert_eq!(record.sequence(), 7);
    assert_eq!(
        record.to_string(),
        "severity=warning code=42 value=9 sequence=7"
    );
}

/// Startup bounds are programmer errors: a zero capacity fails stop.
#[test]
#[should_panic(expected = "at least one slot")]
fn zero_capacity_is_rejected() {
    let _ring = TelemetryRing::new(0, OverflowPolicy::RejectAtIngress);
}

/// The hard capacity ceiling bounds memory for every ring.
#[test]
#[should_panic(expected = "TELEMETRY_CAPACITY_MAX")]
fn oversized_capacity_is_rejected() {
    let _ring = TelemetryRing::new(
        TELEMETRY_CAPACITY_MAX.saturating_add(1),
        OverflowPolicy::RejectAtIngress,
    );
}
