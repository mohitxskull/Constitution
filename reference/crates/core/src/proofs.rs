//! Kani proofs for bounds, handle generations, lease time and terminal states.
//!
//! Compiled only by `cargo kani` (`#[cfg(kani)]`); excluded from product, test and Miri builds.

use crate::arena::FixedArena;
use crate::command::{LifecycleEvent, LifecycleState, transition};
use crate::error::ErrorKind;
use crate::id::{CommandId, Digest};
use crate::lease::WatchdogLease;
use crate::policy::{Intent, evaluate_admission};
use crate::time::MonotonicNanos;
use crate::unit::{Millimeters, TRAVEL_MM_MAX};

/// `[INV-CORE-01]` Accepted addition stays in the physical range and never decreases.
#[kani::proof]
fn millimeters_addition_stays_within_travel_bound() {
    let left: u32 = kani::any();
    let right: u32 = kani::any();
    let Ok(start) = Millimeters::try_new(left) else {
        return;
    };
    let Ok(step) = Millimeters::try_new(right) else {
        return;
    };
    if let Ok(total) = start.try_add(step) {
        let raw = total.as_u32();
        assert!(raw <= TRAVEL_MM_MAX);
        assert!(raw >= start.as_u32());
        assert!(raw >= step.as_u32());
    }
}

/// `[INV-CORE-01]` An accepted nanosecond addition is exact and ordered.
#[kani::proof]
fn monotonic_addition_is_exact_when_accepted() {
    let origin: u64 = kani::any();
    let delta: u64 = kani::any();
    let start = MonotonicNanos::new(origin);
    if let Ok(end) = start.try_add_ns(delta) {
        assert!(end >= start);
        assert_eq!(end.as_u64() - origin, delta);
    }
}

/// A released handle stays stale even after its slot is reused.
#[kani::proof]
#[kani::unwind(4)]
fn released_handle_stays_stale_after_reuse() {
    let mut arena = FixedArena::with_capacity_exact(2);
    let first: u8 = kani::any();
    let second: u8 = kani::any();
    let Ok(handle) = arena.insert(first) else {
        return;
    };
    let Ok(returned) = arena.remove(handle) else {
        return;
    };
    assert_eq!(returned, first);
    assert!(matches!(arena.get(handle), Err(err) if err.kind() == ErrorKind::StaleHandle));
    let Ok(reused) = arena.insert(second) else {
        return;
    };
    assert!(matches!(arena.get(handle), Err(err) if err.kind() == ErrorKind::StaleHandle));
    assert!(matches!(arena.get(reused), Ok(value) if *value == second));
}

/// `[INV-CORE-05]` A claim transfers authority only inside the half-open lease.
#[kani::proof]
fn lease_claim_is_time_bounded_and_single_use() {
    let start: u64 = kani::any();
    let duration: u64 = kani::any();
    let now: u64 = kani::any();
    let Ok(lease) = WatchdogLease::confirmed(MonotonicNanos::new(start), duration) else {
        return;
    };
    let intent = Intent {
        command_id: CommandId::try_new(1).expect("constant nonzero id"),
        step_mm: Millimeters::try_new(1).expect("constant in range"),
        command_hash: Digest::new([7; 32]),
    };
    let mut pending = Some(evaluate_admission(intent).expect("constant policy approval"));
    match lease.claim(MonotonicNanos::new(now), &mut pending) {
        Ok(permit) => {
            assert!(lease.active(MonotonicNanos::new(now)));
            assert!(pending.is_none());
            assert_eq!(permit.consume(MonotonicNanos::new(now)), Ok(intent));
        }
        Err(_) => assert!(pending.is_some()),
    }
}

/// `[INV-CORE-04]` A completed command rejects every event and emits no effect.
#[kani::proof]
fn completed_state_rejects_every_event() {
    let command_id = CommandId::try_new(1).expect("constant nonzero id");
    let event = match kani::any::<u8>() {
        0 => LifecycleEvent::PersistCommitted { command_id },
        1 => LifecycleEvent::DispatchClaimed,
        2 => LifecycleEvent::TransportTimeout { command_id },
        _ => LifecycleEvent::Confirmed,
    };
    assert!(transition(LifecycleState::Completed, event, MonotonicNanos::new(0)).is_err());
}
