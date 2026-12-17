//! `[INV-TELEMETRY-01..04]` Non-blocking production, overflow taxonomy and exact accounting.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::time::Duration;

use super::{
    DrainSummary, EmitOutcome, OverflowPolicy, Severity, TELEMETRY_CAPACITY_MAX, TelemetryDrain,
    TelemetryRecord, TelemetryRing,
};

fn telemetry_ring(capacity: usize, policy: OverflowPolicy) -> TelemetryRing {
    TelemetryRing::new(capacity, policy)
}

/// Extract the stamped sequence from one formatted record line.
fn sequence_of(line: &str) -> u64 {
    line.rsplit_once("sequence=")
        .expect("formatted record has a sequence field")
        .1
        .parse()
        .expect("sequence is a decimal u64")
}

/// Extract the scalar value from one formatted record line.
fn value_of(line: &str) -> u64 {
    line.rsplit_once("value=")
        .expect("formatted record has a value field")
        .1
        .split_whitespace()
        .next()
        .expect("value is followed by a space")
        .parse()
        .expect("value is a decimal u64")
}

/// Drain every retained record and extract the stamped sequences from the formatted lines.
fn drain_sequences(ring: &TelemetryRing) -> (Vec<u64>, DrainSummary) {
    let mut output = String::new();
    let summary = ring.drain(&mut output).expect("string sink cannot fail");
    (output.lines().map(sequence_of).collect(), summary)
}

/// Drain a split drain handle into a `String` and extract the stamped sequences.
fn drain_handle_sequences(drain: &TelemetryDrain) -> (Vec<u64>, DrainSummary) {
    let mut output = String::new();
    let summary = drain.drain(&mut output).expect("string sink cannot fail");
    (output.lines().map(sequence_of).collect(), summary)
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

/// [INV-TELEMETRY-01] [SEC-06] A producer and a drain on different threads lose no record.
///
/// The producer retries every visible rejection, so each value is admitted exactly once, and
/// the drain must observe the full admission order while it runs concurrently.
#[test]
fn split_producer_and_drain_lose_no_records() {
    const TOTAL: u64 = 2_000;
    let ring = telemetry_ring(8, OverflowPolicy::RejectAtIngress);
    let (producer, drain) = ring.split();
    let done = AtomicBool::new(false);
    let done = &done;
    std::thread::scope(|scope| {
        let producer_thread = scope.spawn(move || {
            let mut accepted = 0_u64;
            let mut rejected = 0_u64;
            for value in 0..TOTAL {
                loop {
                    match producer.emit(Severity::Info, 1, value) {
                        EmitOutcome::Accepted(_) => {
                            accepted = accepted.saturating_add(1);
                            break;
                        }
                        EmitOutcome::Rejected(_) => {
                            rejected = rejected.saturating_add(1);
                            std::thread::yield_now();
                        }
                        EmitOutcome::Coalesced { .. } | EmitOutcome::Halted(_) => {
                            assert_ne!(
                                producer.policy(),
                                OverflowPolicy::RejectAtIngress,
                                "RejectAtIngress never coalesces or halts"
                            );
                        }
                    }
                }
            }
            done.store(true, Ordering::SeqCst);
            (accepted, rejected)
        });
        let drain_thread = scope.spawn(move || {
            let mut output = String::new();
            loop {
                let summary = drain.drain(&mut output).expect("string sink cannot fail");
                if done.load(Ordering::SeqCst) {
                    // Close the empty-check/done-check race: no send can follow the flag.
                    let final_summary = drain.drain(&mut output).expect("string sink cannot fail");
                    if final_summary.drained() == 0 {
                        return (output, final_summary);
                    }
                } else if summary.drained() == 0 {
                    std::thread::yield_now();
                }
            }
        });
        let (accepted, rejected) = producer_thread.join().expect("producer completes");
        let (output, summary) = drain_thread.join().expect("drain completes");
        assert_eq!(accepted, TOTAL);
        assert_eq!(
            summary.dropped(),
            rejected,
            "every rejection is counted once"
        );
        let values: Vec<u64> = output.lines().map(value_of).collect();
        assert_eq!(
            values,
            (0..TOTAL).collect::<Vec<u64>>(),
            "no record is lost or reordered"
        );
    });
}

/// Test sink that accepts lines until its budget is exhausted, then fails every write.
struct LineLimitedSink {
    text: String,
    lines_left: usize,
}

impl LineLimitedSink {
    fn new(lines_left: usize) -> Self {
        Self {
            text: String::new(),
            lines_left,
        }
    }
}

impl fmt::Write for LineLimitedSink {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if self.lines_left == 0 {
            return Err(fmt::Error);
        }
        self.text.push_str(text);
        self.lines_left = self.lines_left.saturating_sub(text.matches('\n').count());
        Ok(())
    }
}

/// [INV-TELEMETRY-04] A sink error retains the failed record and every queued record.
#[test]
fn sink_error_retains_records_for_the_next_drain() {
    let ring = telemetry_ring(4, OverflowPolicy::RejectAtIngress);
    for value in 1..=3 {
        assert!(matches!(
            ring.emit(Severity::Info, 1, value),
            EmitOutcome::Accepted(_)
        ));
    }
    let (_, drain) = ring.split();
    let mut failing = LineLimitedSink::new(1);
    assert_eq!(drain.drain(&mut failing), Err(fmt::Error));
    assert_eq!(
        failing.text.lines().count(),
        1,
        "the first record was written"
    );

    let mut still_failing = LineLimitedSink::new(0);
    assert_eq!(
        drain.drain(&mut still_failing),
        Err(fmt::Error),
        "the retained record is retried before any queued record"
    );

    let (sequences, summary) = drain_handle_sequences(&drain);
    assert_eq!(sequences, [2, 3], "the failed record is not lost");
    assert_eq!(summary.drained(), 2);
    assert_eq!(summary.dropped(), 0, "a sink error is not a drop");
}

/// [INV-TELEMETRY-04] Dropping a drain with a pending record counts it as a drop.
#[test]
fn dropping_a_drain_counts_its_pending_record() {
    let ring = telemetry_ring(2, OverflowPolicy::RejectAtIngress);
    assert!(matches!(
        ring.emit(Severity::Info, 1, 7),
        EmitOutcome::Accepted(_)
    ));
    let (producer, drain) = ring.split();
    let mut failing = LineLimitedSink::new(0);
    assert_eq!(drain.drain(&mut failing), Err(fmt::Error));
    assert_eq!(producer.dropped(), 0, "pending is not lost yet");
    drop(drain);
    assert_eq!(
        producer.dropped(),
        1,
        "dropping the drain counts its pending record"
    );
}

/// [INV-TELEMETRY-02] `CoalesceLatest` keeps its eviction semantics after splitting.
#[test]
fn split_coalesce_latest_evicts_the_oldest_record() {
    let ring = telemetry_ring(1, OverflowPolicy::CoalesceLatest);
    let (producer, drain) = ring.split();
    assert!(matches!(
        producer.emit(Severity::Info, 1, 10),
        EmitOutcome::Accepted(_)
    ));
    assert_eq!(
        producer.emit(Severity::Warning, 2, 11),
        EmitOutcome::Coalesced {
            retained: TelemetryRecord::new(Severity::Warning, 2, 11, 2),
            evicted: TelemetryRecord::new(Severity::Info, 1, 10, 1),
        }
    );
    assert_eq!(producer.dropped(), 1);
    let (sequences, summary) = drain_handle_sequences(&drain);
    assert_eq!(sequences, [2]);
    assert_eq!(summary.dropped(), 1);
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
