//! Compiler and behavior evidence for the policy boundary.

use demo_core::{
    CommandId, Digest, ErrorKind, Intent, Millimeters, SINGLE_STEP_MM_MAX, evaluate_admission,
};

/// [INV-CORE-02] Only the policy may create a permit. Pin each failure separately.
#[test]
fn permit_unauthorized_usage_rejected() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/it/forge.rs");
    cases.compile_fail("tests/it/mint.rs");
    cases.compile_fail("tests/it/duplicate.rs");
    cases.compile_fail("tests/it/default.rs");
    cases.compile_fail("tests/it/reuse.rs");
}

/// [INV-CORE-06] A wall timestamp cannot be compared with a local monotonic timestamp.
#[test]
fn clock_domains_reject_cross_domain_comparison() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/it/clock_domains.rs");
}

/// [INV-CORE-02] Admission preserves the exact digest through single consumption.
#[test]
fn permit_boundary_enforces_limit_and_preserves_digest() {
    let digest = Digest::new([42; 32]);
    let limit = Millimeters::try_new(SINGLE_STEP_MM_MAX).expect("valid limit");
    let intent = Intent {
        command_id: CommandId::try_new(1).expect("id"),
        step_mm: limit,
        command_hash: digest,
    };
    let approved = evaluate_admission(intent).expect("inclusive limit");
    assert_eq!(approved.consume(), intent);
    let above = Millimeters::try_new(SINGLE_STEP_MM_MAX.checked_add(1).expect("successor"))
        .expect("first step above policy limit");
    let denied = evaluate_admission(Intent {
        step_mm: above,
        ..intent
    })
    .expect_err("excess denied");
    assert_eq!(denied.kind(), ErrorKind::PolicyDenied);
}

/// [INV-CORE-04] Exercise all 20 state/event pairs against the documented transition matrix.
#[test]
fn lifecycle_edges_match_matrix() {
    use LifecycleState::{Ambiguous, Completed, Dispatched, Pending, Ready};
    use demo_core::{Effect, LifecycleEvent, LifecycleState, MonotonicNanos, transition};
    let command_id = CommandId::try_new(9).expect("id");
    let events = [
        LifecycleEvent::PersistCommitted { command_id },
        LifecycleEvent::DispatchClaimed,
        LifecycleEvent::TransportTimeout { command_id },
        LifecycleEvent::Confirmed,
    ];
    let ready = Some((Ready, Some(Effect::OfferDispatch { command_id })));
    let sent = Some((Dispatched, None));
    let query = Some((
        Ambiguous,
        Some(Effect::QueryAuthoritativeState { command_id }),
    ));
    let done = Some((Completed, None));
    for (state, expected) in [
        (Pending, [ready, None, None, None]),
        (Ready, [None, sent, None, None]),
        (Dispatched, [None, None, query, done]),
        (Ambiguous, [None, None, None, done]),
        (Completed, [None; 4]),
    ] {
        for (event, outcome) in events.into_iter().zip(expected) {
            let actual = transition(state, event, MonotonicNanos::new(42));
            match outcome {
                Some(edge) => assert_eq!(actual, Ok(edge), "{state:?} {event:?}"),
                None => assert_eq!(
                    actual.expect_err("illegal edge").kind(),
                    ErrorKind::IllegalTransition
                ),
            }
        }
    }
}

/// [INV-CORE-05] Failed claims preserve pending authority. Success consumes it once.
#[test]
fn lease_boundaries_preserve_pending_permit_on_rejection() {
    use demo_core::{MonotonicNanos, WatchdogLease};
    let start = MonotonicNanos::new(10);
    let intent = Intent {
        command_id: CommandId::try_new(1).expect("id"),
        step_mm: Millimeters::default(),
        command_hash: Digest::new([9; 32]),
    };
    let mut pending = Some(evaluate_admission(intent).expect("approved"));
    assert!(WatchdogLease::confirmed(start, 0).is_err());
    let lease = WatchdogLease::confirmed(start, 5).expect("lease");
    for time in [9, 15, 16] {
        assert!(
            lease
                .claim(MonotonicNanos::new(time), &mut pending)
                .is_err()
        );
        assert!(pending.is_some());
    }
    let handoff = lease.claim(start, &mut pending).expect("inclusive start");
    assert!(lease.claim(start, &mut pending).is_err());
    assert_eq!(
        handoff
            .consume(MonotonicNanos::new(14))
            .expect("last instant"),
        intent
    );

    // A wide lease stays active while the clock is still behind the claim.
    let early = WatchdogLease::confirmed(MonotonicNanos::new(0), 10).expect("wide lease");
    let mut pending = Some(evaluate_admission(intent).expect("approved"));
    let handoff = early
        .claim(MonotonicNanos::new(5), &mut pending)
        .expect("claim");
    assert!(
        handoff.consume(MonotonicNanos::new(4)).is_err(),
        "regressed clock"
    );

    // The claim instant itself remains valid, while the exclusive lease end does not.
    let mut pending = Some(evaluate_admission(intent).expect("approved"));
    let handoff = early
        .claim(MonotonicNanos::new(5), &mut pending)
        .expect("claim");
    assert_eq!(
        handoff
            .consume(MonotonicNanos::new(5))
            .expect("same instant"),
        intent
    );
    let mut pending = Some(evaluate_admission(intent).expect("approved"));
    let handoff = early
        .claim(MonotonicNanos::new(5), &mut pending)
        .expect("claim");
    assert!(
        handoff.consume(MonotonicNanos::new(10)).is_err(),
        "exclusive end"
    );
}
