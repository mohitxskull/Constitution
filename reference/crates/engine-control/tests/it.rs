//! [INV-ENG-01..04] Public engine traces for retries, revocation and effect ordering.
#![cfg(test)]

use demo_core::{CommandId, Digest, Intent, Millimeters, MonotonicNanos};
use demo_engine_control::{Engine, EngineConfig, ErrorKind};
use demo_ports::{InboundEvent, OutboundCommand, Outbox};

fn setup() -> (Engine, CommandId, Intent, Outbox) {
    let mut engine = Engine::new(EngineConfig::try_new(1, 10).expect("bounds"));
    engine.arm_nominal(NOW).expect("initial lease");
    let command_id = CommandId::try_new(1).expect("id");
    let request = Intent {
        command_id,
        step_mm: Millimeters::try_new(7).expect("bounded"),
        command_hash: Digest::new([3; 32]),
    };
    (engine, command_id, request, Outbox::with_capacity_exact(1))
}

const NOW: MonotonicNanos = MonotonicNanos::new(1);

#[test]
fn submit_full_queue_preserves_retry() {
    let (mut engine, _, request, mut output) = setup();
    let existing = OutboundCommand::RenewWatchdog { now_mono_ns: NOW };
    output.push(existing).expect("fill");
    let err = engine
        .step(NOW, InboundEvent::SubmitActuation(request), &mut output)
        .expect_err("full");
    assert_eq!(err.kind(), ErrorKind::OutboxFull);
    assert_eq!(output.as_slice(), &[existing]);
    output.clear();
    engine
        .step(NOW, InboundEvent::SubmitActuation(request), &mut output)
        .expect("retry");
    assert!(matches!(
        output.as_slice(),
        [OutboundCommand::PersistIntent(_)]
    ));
}

#[test]
fn persisted_full_queue_preserves_retry() {
    let (mut engine, _, request, mut output) = setup();
    engine
        .step(NOW, InboundEvent::SubmitActuation(request), &mut output)
        .expect("submit");
    let ack = InboundEvent::IntentPersisted(request);
    let err = engine.step(NOW, ack, &mut output).expect_err("full");
    assert_eq!(err.kind(), ErrorKind::OutboxFull);
    output.clear();
    engine.step(NOW, ack, &mut output).expect("retry");
    assert!(matches!(
        output.as_slice(),
        [OutboundCommand::DispatchReady { .. }]
    ));
}

#[test]
fn persisted_after_halt_never_dispatches() {
    let (mut engine, _, request, mut output) = setup();
    engine
        .step(NOW, InboundEvent::SubmitActuation(request), &mut output)
        .expect("submit");
    output.clear();
    engine.halt();
    let err = engine
        .step(NOW, InboundEvent::IntentPersisted(request), &mut output)
        .expect_err("revoked");
    assert_eq!(err.kind(), ErrorKind::InterlockHalted);
    assert!(output.as_slice().is_empty());
}

fn ready() -> (Engine, Intent, Outbox) {
    let (mut engine, command_id, intent, mut output) = setup();
    engine
        .step(NOW, InboundEvent::SubmitActuation(intent), &mut output)
        .expect("submit");
    output.clear();
    engine
        .step(NOW, InboundEvent::IntentPersisted(intent), &mut output)
        .expect("commit");
    assert_eq!(
        output.as_slice(),
        &[OutboundCommand::DispatchReady { command_id }]
    );
    (engine, intent, output)
}

#[test]
fn dispatch_claim_requires_matching_receipt_and_is_single_use() {
    let (mut engine, id, intent, mut output) = setup();
    engine
        .step(NOW, InboundEvent::SubmitActuation(intent), &mut output)
        .expect("submit");
    output.clear();
    assert!(engine.claim_dispatch(NOW, id).is_err());
    for different in [
        Intent {
            command_hash: Digest::new([8; 32]),
            ..intent
        },
        Intent {
            step_mm: Millimeters::default(),
            ..intent
        },
    ] {
        for event in [
            InboundEvent::SubmitActuation(different),
            InboundEvent::IntentPersisted(different),
        ] {
            let err = engine.step(NOW, event, &mut output).expect_err("mismatch");
            assert_eq!(err.kind(), ErrorKind::IntentMismatch);
            assert!(output.as_slice().is_empty());
        }
    }
    engine
        .step(NOW, InboundEvent::IntentPersisted(intent), &mut output)
        .expect("correct receipt");
    assert!(
        engine
            .step(
                NOW,
                InboundEvent::BusConfirmed { command_id: id },
                &mut output
            )
            .is_err()
    );
    let permit = engine
        .claim_dispatch(MonotonicNanos::new(10), id)
        .expect("before expiry");
    assert_eq!(
        permit.consume(MonotonicNanos::new(10)).expect("live"),
        intent
    );
    assert!(engine.claim_dispatch(MonotonicNanos::new(10), id).is_err());
}

#[test]
fn queued_notification_after_revocation_cannot_release_authority() {
    for time in [0, 11, 12] {
        let (mut engine, intent, _) = ready();
        assert!(
            engine
                .claim_dispatch(MonotonicNanos::new(time), intent.command_id)
                .is_err()
        );
        assert_eq!(
            engine.mode(),
            demo_engine_control::OperatingMode::EmergencyHalt
        );
        assert!(engine.arm_nominal(MonotonicNanos::new(13)).is_err());
    }
    let (mut engine, intent, _) = ready();
    engine.halt();
    assert!(engine.claim_dispatch(NOW, intent.command_id).is_err());
}

#[test]
fn timeout_and_tick_full_queue_preserve_prior_output() {
    let (mut engine, intent, mut output) = ready();
    let command_id = intent.command_id;
    let permit = engine.claim_dispatch(NOW, command_id).expect("handoff");
    assert_eq!(permit.consume(NOW).expect("live"), intent);
    let timeout = InboundEvent::BusTimedOut { command_id };
    let err = engine.step(NOW, timeout, &mut output).expect_err("full");
    assert_eq!(err.kind(), ErrorKind::OutboxFull);
    output.clear();
    engine.step(NOW, timeout, &mut output).expect("retry");
    let query = OutboundCommand::ReconcileExternal { command_id };
    assert_eq!(output.as_slice(), &[query]);
    let mut batch = Outbox::with_capacity_exact(2);
    batch.push(query).expect("prior effect");
    let err = engine
        .step(NOW, InboundEvent::Tick, &mut batch)
        .expect_err("partial batch");
    assert_eq!(err.kind(), ErrorKind::OutboxFull);
    assert_eq!(batch.as_slice(), &[query]);
    batch.clear();
    engine
        .step(NOW, InboundEvent::Tick, &mut batch)
        .expect("retry tick");
    assert_eq!(
        batch.as_slice(),
        &[query, OutboundCommand::RenewWatchdog { now_mono_ns: NOW }]
    );
    engine
        .step(NOW, InboundEvent::BusConfirmed { command_id }, &mut batch)
        .expect("reconciled");
    assert!(engine.claim_dispatch(NOW, command_id).is_err());
}

#[test]
fn duplicate_and_capacity_failure_leave_original_pending() {
    let (mut engine, id, intent, mut output) = setup();
    let request = InboundEvent::SubmitActuation(intent);
    engine.step(NOW, request, &mut output).expect("submit");
    engine.step(NOW, request, &mut output).expect("idempotent");
    assert_eq!(output.as_slice(), &[OutboundCommand::PersistIntent(intent)]);
    output.clear();
    let other = Intent {
        command_id: CommandId::try_new(2).expect("second"),
        ..intent
    };
    let err = engine
        .step(NOW, InboundEvent::SubmitActuation(other), &mut output)
        .expect_err("capacity");
    assert_eq!(err.kind(), ErrorKind::Domain);
    assert!(output.as_slice().is_empty());
    engine
        .step(NOW, InboundEvent::IntentPersisted(intent), &mut output)
        .expect("original");
    assert_eq!(
        output.as_slice(),
        &[OutboundCommand::DispatchReady { command_id: id }]
    );
}

#[test]
fn renewal_request_does_not_extend_expired_grant() {
    let (mut engine, intent, mut output) = ready();
    output.clear();
    let before = MonotonicNanos::new(10);
    engine
        .step(before, InboundEvent::Tick, &mut output)
        .expect("tick");
    assert_eq!(
        output.as_slice(),
        &[OutboundCommand::RenewWatchdog {
            now_mono_ns: before
        }]
    );
    output.clear();
    let deadline = MonotonicNanos::new(11);
    engine
        .step(deadline, InboundEvent::Tick, &mut output)
        .expect("expired tick");
    assert!(output.as_slice().is_empty());
    assert!(engine.claim_dispatch(deadline, intent.command_id).is_err());
}

#[test]
fn overflow_and_clock_regression_fail_closed() {
    let mut engine = Engine::new(EngineConfig::try_new(1, 10).expect("config"));
    assert!(engine.arm_nominal(MonotonicNanos::new(u64::MAX)).is_err());
    assert_eq!(engine.mode(), demo_engine_control::OperatingMode::SafeHold);
    let (mut armed, intent, _) = ready();
    let handoff = armed
        .claim_dispatch(MonotonicNanos::new(2), intent.command_id)
        .expect("handoff");
    assert!(handoff.consume(NOW).is_err());
}
