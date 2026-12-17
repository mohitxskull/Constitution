//! [INV-ENG-01..04] Public engine traces for retries, revocation and effect ordering.
#![cfg(test)]

mod it {
    #[cfg(not(miri))]
    mod model;
}

#[cfg(not(miri))]
use std::process::Command;

use demo_core::{CommandId, Digest, Intent, Millimeters, MonotonicNanos};
use demo_engine_control::{Engine, EngineConfig, ErrorKind, OperatingMode};
use demo_ports::{InboundEvent, OutboundCommand, Outbox};

// Why: dhat's vetted counting allocator proves [MEM-01] without `unsafe impl GlobalAlloc` here.
// Miri cannot execute the child-process isolation the proof needs, so both are compiled out there.
#[cfg(not(miri))]
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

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

/// [INV-ENG-03] A capacity error preserves the prior outbox and command lifecycle.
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

/// [INV-ENG-01] Dispatch follows only a durable intent confirmation.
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
    assert_eq!(output.as_slice(), []);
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

/// [INV-ENG-04] [HAZ-ENG-01] A matching receipt releases exactly one permit.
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
            assert_eq!(output.as_slice(), []);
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
    engine
        .step(NOW, InboundEvent::Tick, &mut batch)
        .expect("renewal fits");
    let renewal = OutboundCommand::RenewWatchdog { now_mono_ns: NOW };
    assert_eq!(batch.as_slice(), &[query, renewal]);
    let err = engine
        .step(NOW, InboundEvent::Tick, &mut batch)
        .expect_err("full outbox rejects the tick");
    assert_eq!(err.kind(), ErrorKind::OutboxFull);
    assert_eq!(batch.as_slice(), &[query, renewal], "prefix preserved");
    batch.clear();
    engine
        .step(NOW, InboundEvent::Tick, &mut batch)
        .expect("retry tick");
    assert_eq!(batch.as_slice(), &[renewal, query]);
    engine
        .step(NOW, InboundEvent::BusConfirmed { command_id }, &mut batch)
        .expect("reconciled");
    assert!(engine.claim_dispatch(NOW, command_id).is_err());
}

/// [MEM-05] Tick renews the watchdog before a bounded reconciliation slice.
#[test]
fn tick_renews_watchdog_when_reconciliation_exceeds_outbox() {
    let mut engine = Engine::new(EngineConfig::try_new(2, 10).expect("bounds"));
    engine.arm_nominal(NOW).expect("initial lease");
    let mut output = Outbox::with_capacity_exact(2);
    for raw in [1_u64, 2] {
        let intent = Intent {
            command_id: CommandId::try_new(raw).expect("id"),
            step_mm: Millimeters::try_new(7).expect("bounded"),
            command_hash: Digest::new([u8::try_from(raw).expect("id fits a byte"); 32]),
        };
        engine
            .step(NOW, InboundEvent::SubmitActuation(intent), &mut output)
            .expect("submit");
        output.clear();
        engine
            .step(NOW, InboundEvent::IntentPersisted(intent), &mut output)
            .expect("persist");
        output.clear();
        engine
            .claim_dispatch(NOW, intent.command_id)
            .expect("handoff")
            .consume(NOW)
            .expect("live");
        engine
            .step(
                NOW,
                InboundEvent::BusTimedOut {
                    command_id: intent.command_id,
                },
                &mut output,
            )
            .expect("timeout");
        output.clear();
    }
    for expected in [1_u64, 2] {
        engine
            .step(NOW, InboundEvent::Tick, &mut output)
            .expect("tick must always renew the watchdog");
        assert_eq!(
            output.as_slice(),
            &[
                OutboundCommand::RenewWatchdog { now_mono_ns: NOW },
                OutboundCommand::ReconcileExternal {
                    command_id: CommandId::try_new(expected).expect("id"),
                },
            ]
        );
        output.clear();
    }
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
    assert_eq!(output.as_slice(), []);
    engine
        .step(NOW, InboundEvent::IntentPersisted(intent), &mut output)
        .expect("original");
    assert_eq!(
        output.as_slice(),
        &[OutboundCommand::DispatchReady { command_id: id }]
    );
}

/// [INV-ENG-02] Watchdog renewals emit only outside a halted mode.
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
    assert_eq!(output.as_slice(), []);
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

/// [INV-ENG-05] A fresh engine exposes no startup report before arming.
#[test]
fn startup_report_is_absent_before_arming() {
    let engine = Engine::new(EngineConfig::try_new(2, 10).expect("config"));
    assert!(engine.startup_report().is_none());
}

/// [INV-ENG-05] Arming records the exact effective configuration and monotonic time.
#[test]
fn startup_report_exposes_exact_config_and_armed_time() {
    let mut engine = Engine::new(EngineConfig::try_new(2, 10).expect("config"));
    let armed_at = MonotonicNanos::new(5);
    engine.arm_nominal(armed_at).expect("arm");
    let report = engine.startup_report().expect("report after arming");
    assert_eq!(report.active_slots_max(), 2);
    assert_eq!(report.watchdog_lease_ns_max(), 10);
    assert_eq!(report.armed_at(), armed_at);
    assert_eq!(
        report.to_string(),
        "startup report: active_slots_max=2, watchdog_lease_ns_max=10, armed_at_ns=5"
    );
}

/// [INV-ENG-05] Repeated arming is rejected and preserves the first startup report.
#[test]
fn repeated_arming_preserves_first_startup_report() {
    let mut engine = Engine::new(EngineConfig::try_new(1, 10).expect("config"));
    engine
        .arm_nominal(MonotonicNanos::new(1))
        .expect("first arm");
    let first = engine.startup_report().expect("first report");
    let err = engine
        .arm_nominal(MonotonicNanos::new(2))
        .expect_err("second arm must be rejected");
    assert_eq!(err.kind(), ErrorKind::AuthorityDenied);
    assert_eq!(engine.startup_report(), Some(first));
}

/// [INV-ENG-05] A regressing clock is rejected before arming and records no report.
#[test]
fn clock_regression_leaves_startup_report_absent() {
    let mut engine = Engine::new(EngineConfig::try_new(1, 10).expect("config"));
    let mut output = Outbox::with_capacity_exact(1);
    engine
        .step(MonotonicNanos::new(5), InboundEvent::Tick, &mut output)
        .expect("tick advances observed time");
    let err = engine
        .arm_nominal(MonotonicNanos::new(4))
        .expect_err("regressing arm must be rejected");
    assert_eq!(err.kind(), ErrorKind::AuthorityDenied);
    assert!(engine.startup_report().is_none());
}

/// [INV-ENG-05] A lease deadline overflow is rejected and records no report.
#[test]
fn deadline_overflow_leaves_startup_report_absent() {
    let mut engine = Engine::new(EngineConfig::try_new(1, u64::MAX).expect("config"));
    let err = engine
        .arm_nominal(MonotonicNanos::new(1))
        .expect_err("overflowing deadline must be rejected");
    assert_eq!(err.kind(), ErrorKind::Domain);
    assert_eq!(engine.mode(), OperatingMode::SafeHold);
    assert!(engine.startup_report().is_none());
}

#[derive(Debug, Clone, Copy)]
enum Action {
    Step(MonotonicNanos, InboundEvent),
    Claim(MonotonicNanos, CommandId),
}

fn recorded_states(actions: &[Action]) -> Result<Vec<Vec<u8>>, demo_engine_control::Error> {
    let mut engine = Engine::new(EngineConfig::try_new(4, 10).expect("bounds"));
    engine.arm_nominal(MonotonicNanos::new(1)).expect("arm");
    let mut outbox = Outbox::with_capacity_exact(4);
    let mut states = Vec::new();
    for action in actions {
        match *action {
            Action::Step(now, event) => engine.step(now, event, &mut outbox)?,
            Action::Claim(now, id) => {
                let _authority = engine.claim_dispatch(now, id)?;
            }
        }
        outbox.clear();
        states.push(engine.state_bytes());
    }
    Ok(states)
}

/// [FSM-05] Replaying the recorded actions reproduces every canonical state.
#[test]
fn recorded_actions_replay_bit_exact_and_detect_tampering() {
    let intent = Intent {
        command_id: CommandId::try_new(9).expect("id"),
        step_mm: Millimeters::try_new(3).expect("bounded"),
        command_hash: Digest::new([4; 32]),
    };
    let id = intent.command_id;
    let actions = [
        Action::Step(
            MonotonicNanos::new(2),
            InboundEvent::SubmitActuation(intent),
        ),
        Action::Step(
            MonotonicNanos::new(3),
            InboundEvent::IntentPersisted(intent),
        ),
        Action::Claim(MonotonicNanos::new(4), id),
        Action::Step(
            MonotonicNanos::new(5),
            InboundEvent::BusTimedOut { command_id: id },
        ),
        Action::Step(
            MonotonicNanos::new(6),
            InboundEvent::BusConfirmed { command_id: id },
        ),
        Action::Step(MonotonicNanos::new(7), InboundEvent::Tick),
    ];
    let recorded = recorded_states(&actions).expect("recorded run");
    assert_eq!(recorded_states(&actions).expect("replay"), recorded);
    let mut tampered = actions;
    tampered[4] = Action::Step(MonotonicNanos::new(6), InboundEvent::Tick);
    let altered = recorded_states(&tampered).expect("altered run still succeeds");
    assert_ne!(altered.last(), recorded.last(), "tampering must diverge");
}

#[cfg(not(miri))]
const OUTBOX_CAPACITY: usize = 2;

/// Drive every hot-path branch once: submit, durable confirmation, dispatch handoff, timeout,
/// paced ambiguous reconciliation on tick, confirmation, nominal tick, arena exhaustion and
/// outbox exhaustion.
#[cfg(not(miri))]
fn run_hot_path(engine: &mut Engine, output: &mut Outbox, intent: Intent) {
    let command_id = intent.command_id;
    engine
        .step(NOW, InboundEvent::SubmitActuation(intent), output)
        .expect("submit");
    output.clear();
    engine
        .step(NOW, InboundEvent::IntentPersisted(intent), output)
        .expect("persist");
    output.clear();
    let permit = engine.claim_dispatch(NOW, command_id).expect("claim");
    assert_eq!(permit.consume(NOW).expect("live permit"), intent);
    engine
        .step(NOW, InboundEvent::BusTimedOut { command_id }, output)
        .expect("timeout");
    // The timeout query occupies one slot; the tick renews the watchdog in the other.
    engine
        .step(NOW, InboundEvent::Tick, output)
        .expect("renewal precedes reconciliation");
    let err = engine
        .step(NOW, InboundEvent::Tick, output)
        .expect_err("full outbox rejects the tick");
    assert_eq!(err.kind(), ErrorKind::OutboxFull);
    output.clear();
    engine
        .step(NOW, InboundEvent::Tick, output)
        .expect("ambiguous tick");
    output.clear();
    engine
        .step(NOW, InboundEvent::BusConfirmed { command_id }, output)
        .expect("confirm");
    engine
        .step(NOW, InboundEvent::Tick, output)
        .expect("nominal tick");
    output.clear();
    // The sealed command released its slot, so the next command is admitted.
    let second = InboundEvent::SubmitActuation(Intent {
        command_id: CommandId::try_new(2).expect("second id"),
        ..intent
    });
    engine
        .step(NOW, second, output)
        .expect("reclaimed slot admits a new command");
    output.clear();
    // The single slot is occupied again: a third command is rejected by the arena.
    let third = InboundEvent::SubmitActuation(Intent {
        command_id: CommandId::try_new(3).expect("third id"),
        ..intent
    });
    let err = engine.step(NOW, third, output).expect_err("arena full");
    assert_eq!(err.kind(), ErrorKind::Domain);
    // A full outbox is rejected before the arena is consulted.
    output
        .push(OutboundCommand::RenewWatchdog { now_mono_ns: NOW })
        .expect("fill outbox");
    output
        .push(OutboundCommand::RenewWatchdog { now_mono_ns: NOW })
        .expect("fill outbox");
    let err = engine.step(NOW, third, output).expect_err("outbox full");
    assert_eq!(err.kind(), ErrorKind::OutboxFull);
    output.clear();
}

/// [INV-ENG-06] Completed commands release their slots, so a one-slot arena sustains a long life.
#[test]
fn completed_commands_release_slots_for_lifetime_throughput() {
    let mut engine = Engine::new(EngineConfig::try_new(1, 1_000).expect("bounds"));
    engine.arm_nominal(NOW).expect("initial lease");
    let mut output = Outbox::with_capacity_exact(2);
    for raw in 1..=8_u64 {
        let intent = Intent {
            command_id: CommandId::try_new(raw).expect("id"),
            step_mm: Millimeters::try_new(1).expect("bounded"),
            command_hash: Digest::new([u8::try_from(raw).expect("id fits"); 32]),
        };
        engine
            .step(NOW, InboundEvent::SubmitActuation(intent), &mut output)
            .expect("reclaimed slot admits the next command");
        output.clear();
        engine
            .step(NOW, InboundEvent::IntentPersisted(intent), &mut output)
            .expect("persist");
        output.clear();
        engine
            .claim_dispatch(NOW, intent.command_id)
            .expect("claim")
            .consume(NOW)
            .expect("live permit");
        engine
            .step(
                NOW,
                InboundEvent::BusConfirmed {
                    command_id: intent.command_id,
                },
                &mut output,
            )
            .expect("seal");
        assert_eq!(output.as_slice(), []);
    }
}

/// [INV-ENG-06] A stale notification for a reclaimed command cannot reach its reused slot.
#[test]
fn stale_notification_after_reclamation_fails_closed() {
    let mut engine = Engine::new(EngineConfig::try_new(1, 1_000).expect("bounds"));
    engine.arm_nominal(NOW).expect("initial lease");
    let mut output = Outbox::with_capacity_exact(2);
    let first = Intent {
        command_id: CommandId::try_new(1).expect("id"),
        step_mm: Millimeters::try_new(1).expect("bounded"),
        command_hash: Digest::new([1; 32]),
    };
    engine
        .step(NOW, InboundEvent::SubmitActuation(first), &mut output)
        .expect("submit");
    output.clear();
    engine
        .step(NOW, InboundEvent::IntentPersisted(first), &mut output)
        .expect("persist");
    output.clear();
    engine
        .claim_dispatch(NOW, first.command_id)
        .expect("claim")
        .consume(NOW)
        .expect("live permit");
    engine
        .step(
            NOW,
            InboundEvent::BusTimedOut {
                command_id: first.command_id,
            },
            &mut output,
        )
        .expect("timeout");
    output.clear();
    engine
        .step(
            NOW,
            InboundEvent::BusConfirmed {
                command_id: first.command_id,
            },
            &mut output,
        )
        .expect("seal");
    let second = Intent {
        command_id: CommandId::try_new(2).expect("id"),
        command_hash: Digest::new([2; 32]),
        ..first
    };
    engine
        .step(NOW, InboundEvent::SubmitActuation(second), &mut output)
        .expect("released slot is reused");
    output.clear();
    for stale in [
        InboundEvent::BusConfirmed {
            command_id: first.command_id,
        },
        InboundEvent::BusTimedOut {
            command_id: first.command_id,
        },
    ] {
        let err = engine
            .step(NOW, stale, &mut output)
            .expect_err("stale notification must fail closed");
        assert_eq!(err.kind(), ErrorKind::UnknownCommand);
    }
    engine
        .step(NOW, InboundEvent::IntentPersisted(second), &mut output)
        .expect("live command persists");
    output.clear();
    engine
        .claim_dispatch(NOW, second.command_id)
        .expect("live claim")
        .consume(NOW)
        .expect("live permit");
    engine
        .step(
            NOW,
            InboundEvent::BusConfirmed {
                command_id: second.command_id,
            },
            &mut output,
        )
        .expect("live command seals");
}

/// Whether no parallel test can allocate inside the measured section.
///
/// dhat's counters are process-global. `cargo nextest` runs one test per process with
/// `--exact`, and `--test-threads=1` disables libtest's parallel worker pool; otherwise
/// `engine_step_is_zero_alloc` re-executes itself in an isolated child process.
#[cfg(not(miri))]
fn runs_isolated() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let threads_one = args.iter().any(|arg| arg == "--test-threads=1")
        || args
            .windows(2)
            .any(|pair| matches!(pair, [flag, value] if flag == "--test-threads" && value == "1"));
    threads_one
        || (args.iter().any(|arg| arg == "--exact")
            && args
                .iter()
                .any(|arg| arg.contains("engine_step_is_zero_alloc")))
}

/// [MEM-01] The engine hot path performs zero heap allocations.
///
/// dhat counts allocations process-wide, so measurement runs only when this test is alone:
/// under `cargo nextest` (one process per test), with `--test-threads=1`, or in a child
/// process this test re-executes when plain parallel `cargo test` would pollute the counter.
#[cfg(not(miri))]
#[test]
fn engine_step_is_zero_alloc() {
    if !runs_isolated() {
        let output = Command::new(std::env::current_exe().expect("test executable"))
            .args([
                "--exact",
                "engine_step_is_zero_alloc",
                "--test-threads=1",
                "--nocapture",
            ])
            .output()
            .expect("spawn isolated measurement");
        assert!(
            output.status.success(),
            "isolated measurement failed:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    {
        let (mut warm_engine, _, warm_intent, _) = setup();
        let mut warm_output = Outbox::with_capacity_exact(OUTBOX_CAPACITY);
        run_hot_path(&mut warm_engine, &mut warm_output, warm_intent);
    }
    let (mut engine, _, intent, _) = setup();
    let mut output = Outbox::with_capacity_exact(OUTBOX_CAPACITY);
    let _profiler = dhat::Profiler::builder().testing().build();
    let before = dhat::HeapStats::get();
    run_hot_path(&mut engine, &mut output, intent);
    let after = dhat::HeapStats::get();
    assert_eq!(
        after.total_blocks, before.total_blocks,
        "hot path allocated blocks (before={}, after={})",
        before.total_blocks, after.total_blocks
    );
    assert_eq!(
        after.total_bytes, before.total_bytes,
        "hot path allocated bytes (before={}, after={})",
        before.total_bytes, after.total_bytes
    );
}
