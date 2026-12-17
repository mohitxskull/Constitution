//! Stateful `proptest` model oracle for engine safety invariants (`[VER-04]`, `[FSM-01]`–`[FSM-05]`).
//!
//! # Model
//!
//! The model is deliberately simpler than the engine. It tracks only:
//!
//! - `last_time` and `lease`: the monotonic observation time and the half-open watchdog grant.
//! - `halted`: the latched `EmergencyHalt` interlock.
//! - one [`ModelCommand`] per live command id with its immutable [`Intent`] and a coarse
//!   [`Phase`] following the documented lifecycle matrix in `demo_core::command`. A terminal
//!   confirmation reclaims the entry, mirroring the engine's arena release, so the map size
//!   bounds concurrent commands rather than lifetime submissions.
//! - `outbox`: the exact expected effect prefix, so rollback is observable.
//!
//! It never inspects engine internals and never re-derives arena or index mechanics.
//!
//! # Oracles checked after every action
//!
//! - `[INV-ENG-01]`: `DispatchReady` appears only on the matching `IntentPersisted` step and
//!   only while the model holds that command as a submitted intent becoming durable.
//! - `[INV-ENG-04]`: a dispatch permit is returned only with a live lease and a matching
//!   durable intent, and consuming it at the same time returns exactly that intent.
//! - `[INV-ENG-03]`: a rejected step leaves the outbox prefix untouched; successful steps
//!   append exactly the documented effects.
//! - `[MEM-09]`: the outbox never exceeds its pre-allocated capacity.
//! - Unknown or terminal ids never mint authority. The public API names commands by
//!   [`CommandId`], so this is the observable form of `[MEM-02]` stale-arena rejection: a
//!   handle the model does not track can never dispatch, reconcile or claim.
//!
//! `failure_persistence` is disabled (`[VER-04]`), so a failure never writes a
//! `.proptest-regressions` file; the proptest seed is the reproducible counterexample.

use std::collections::BTreeMap;

use demo_core::{CommandId, Digest, Intent, Millimeters, MonotonicNanos, SINGLE_STEP_MM_MAX};
use demo_engine_control::{Engine, EngineConfig, ErrorKind, OperatingMode};
use demo_ports::{InboundEvent, OutboundCommand, Outbox};
use proptest::prelude::*;
use proptest::test_runner::Config as ProptestConfig;

/// Engine command slots: small enough to exercise exhaustion inside a short sequence.
const SLOTS_MAX: u32 = 4;
/// Watchdog lease ceiling in nanoseconds.
const LEASE_NS_MAX: u64 = 1_000_000;
/// Monotonic time at which the engine arms.
const ARMED_AT_NS: u64 = 1;
/// Pre-allocated outbox capacity: two effects, so full-queue rollback is reachable.
const OUTBOX_CAPACITY: usize = 2;
/// Largest generated step value; crosses the policy bound at 250.
const STEP_MM_GENERATED_MAX: u32 = 260;
/// Property cases: the `[VER-04]` `ci` floor.
const CASES: u32 = 256;

/// One generated action: all inputs stay bounded.
#[derive(Debug, Clone, Copy)]
enum Action {
    /// Deliver one engine event.
    Step {
        /// Time shift applied before the event.
        shift: Shift,
        /// Event payload.
        event: Event,
    },
    /// Claim a dispatch permit for one command id.
    Claim {
        /// Time shift applied before the claim.
        shift: Shift,
        /// Bounded command id.
        command_id: u64,
    },
    /// Drain the outbox in both the engine and the model.
    Drain {
        /// Time shift applied before draining.
        shift: Shift,
    },
}

impl Action {
    /// Time shift carried by this action.
    const fn shift(self) -> Shift {
        match self {
            Self::Step { shift, .. } | Self::Claim { shift, .. } | Self::Drain { shift } => shift,
        }
    }
}

/// Monotonic time shift; a regression is rare and clamped at the epoch.
#[derive(Debug, Clone, Copy)]
struct Shift {
    regress: bool,
    delta_ns: u64,
}

impl Shift {
    /// Apply the shift to `now_ns` without wrapping.
    fn apply(self, now_ns: u64) -> u64 {
        if self.regress {
            now_ns.saturating_sub(self.delta_ns)
        } else {
            now_ns.saturating_add(self.delta_ns)
        }
    }
}

/// Intent source for a generated event: explicit, replayed from the model, or deliberately wrong.
#[derive(Debug, Clone, Copy)]
enum IntentSource {
    /// Use the generated step and hash bytes.
    Explicit,
    /// Reuse the model's recorded intent for the id when one exists.
    Recorded,
    /// Flip one digest byte of the recorded intent when one exists.
    Mismatched,
}

/// One generated inbound event with bounded payload.
#[derive(Debug, Clone, Copy)]
enum Event {
    /// Submit an intent.
    Submit {
        /// Bounded command id.
        command_id: u64,
        /// How to derive the intent.
        source: IntentSource,
        /// Requested displacement.
        step_mm: u32,
        /// Digest filler byte.
        hash_byte: u8,
    },
    /// Acknowledge a durable intent.
    Persisted {
        /// Bounded command id.
        command_id: u64,
        /// How to derive the intent.
        source: IntentSource,
        /// Requested displacement.
        step_mm: u32,
        /// Digest filler byte.
        hash_byte: u8,
    },
    /// External bus confirmation.
    Confirmed {
        /// Bounded command id.
        command_id: u64,
    },
    /// External bus timeout or ambiguous acknowledgement.
    TimedOut {
        /// Bounded command id.
        command_id: u64,
    },
    /// Watchdog and reconciliation tick.
    Tick,
}

impl Event {
    /// Resolve generated payload into the exact intent or id the engine will observe.
    fn resolve(self, model: &Model) -> Resolved {
        match self {
            Self::Submit {
                command_id,
                source,
                step_mm,
                hash_byte,
            } => Resolved::Submit(resolve_intent(
                model, command_id, source, step_mm, hash_byte,
            )),
            Self::Persisted {
                command_id,
                source,
                step_mm,
                hash_byte,
            } => Resolved::Persisted(resolve_intent(
                model, command_id, source, step_mm, hash_byte,
            )),
            Self::Confirmed { command_id } => Resolved::Confirmed(command_id_of(command_id)),
            Self::TimedOut { command_id } => Resolved::TimedOut(command_id_of(command_id)),
            Self::Tick => Resolved::Tick,
        }
    }
}

/// Event after payload resolution; `Copy` so it is usable before and after the engine call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resolved {
    /// Intent submission.
    Submit(Intent),
    /// Durable acknowledgement.
    Persisted(Intent),
    /// Bus confirmation.
    Confirmed(CommandId),
    /// Bus timeout.
    TimedOut(CommandId),
    /// Periodic tick.
    Tick,
}

impl Resolved {
    /// Exact inbound value delivered to the engine.
    const fn inbound(self) -> InboundEvent {
        match self {
            Self::Submit(intent) => InboundEvent::SubmitActuation(intent),
            Self::Persisted(intent) => InboundEvent::IntentPersisted(intent),
            Self::Confirmed(command_id) => InboundEvent::BusConfirmed { command_id },
            Self::TimedOut(command_id) => InboundEvent::BusTimedOut { command_id },
            Self::Tick => InboundEvent::Tick,
        }
    }
}

/// Coarse lifecycle phase from the documented transition matrix, not engine internals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Intent submitted; durable write not acknowledged.
    Submitted,
    /// Durable acknowledgement processed; dispatch notification emitted.
    Durable,
    /// Permit handed off to the bus.
    Dispatched,
    /// Bus outcome unknown; reconciliation required.
    Ambiguous,
}

/// One command as the model knows it.
#[derive(Debug, Clone, Copy)]
struct ModelCommand {
    intent: Intent,
    phase: Phase,
}

/// Independent safety model of one armed engine session.
#[derive(Debug)]
struct Model {
    last_time: u64,
    lease: Option<(u64, u64)>,
    halted: bool,
    commands: BTreeMap<u64, ModelCommand>,
    outbox: Vec<OutboundCommand>,
    /// Rotating position in the ordered command map for bounded tick reconciliation.
    tick_cursor: u32,
}

impl Model {
    /// Model an engine armed at `now_ns` with a `lease_ns` watchdog grant.
    fn armed(now_ns: u64, lease_ns: u64) -> Self {
        Self {
            last_time: now_ns,
            lease: Some((now_ns, now_ns.saturating_add(lease_ns))),
            halted: false,
            commands: BTreeMap::new(),
            outbox: Vec::new(),
            tick_cursor: 0,
        }
    }

    /// Advance observed time exactly as the documented interlock does.
    ///
    /// Returns `false` when the sample regressed, which latches the halt and rejects the step.
    fn observe(&mut self, now_ns: u64) -> bool {
        if now_ns < self.last_time {
            self.halt();
            return false;
        }
        self.last_time = now_ns;
        if self.lease.is_some_and(|(_, end)| now_ns >= end) {
            self.halt();
        }
        true
    }

    /// Latch the emergency halt and revoke the lease.
    fn halt(&mut self) {
        self.halted = true;
        self.lease = None;
    }

    /// Whether the interlock admits authority-requiring work.
    fn authority(&self) -> bool {
        !self.halted && self.lease.is_some()
    }

    /// Whether the half-open lease covers `now_ns` and no halt is latched.
    fn lease_active(&self, now_ns: u64) -> bool {
        !self.halted
            && self
                .lease
                .is_some_and(|(start, end)| start <= now_ns && now_ns < end)
    }
}

/// Model prediction for one engine call.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Expectation {
    /// Call succeeds and appends exactly these effects to the outbox.
    Accept(Vec<OutboundCommand>),
    /// Call fails with this typed category and leaves state untouched.
    Reject(ErrorKind),
}

/// Parse a generated raw id; generators never produce zero.
fn command_id_of(raw: u64) -> CommandId {
    CommandId::try_new(raw).expect("generator keeps command ids nonzero")
}

/// Derive the intent a generated event carries.
fn resolve_intent(
    model: &Model,
    command_id: u64,
    source: IntentSource,
    step_mm: u32,
    hash_byte: u8,
) -> Intent {
    let explicit = Intent {
        command_id: command_id_of(command_id),
        step_mm: Millimeters::try_new(step_mm).expect("generator stays within the travel bound"),
        command_hash: Digest::new([hash_byte; 32]),
    };
    let Some(command) = model.commands.get(&command_id) else {
        return explicit;
    };
    match source {
        IntentSource::Explicit => explicit,
        IntentSource::Recorded => command.intent,
        IntentSource::Mismatched => Intent {
            command_hash: Digest::new([mismatched_byte(command.intent); 32]),
            ..command.intent
        },
    }
}

/// One digest byte guaranteed to differ from the recorded intent.
fn mismatched_byte(intent: Intent) -> u8 {
    intent.command_hash.as_bytes().first().copied().unwrap_or(0) ^ 0xFF
}

/// Whether a single push can still fit in the pre-allocated outbox.
fn has_outbox_room(model: &Model) -> bool {
    model.outbox.len() < OUTBOX_CAPACITY
}

/// Predict the outcome of one resolved event from the model alone.
fn expected_step(
    model: &mut Model,
    event: Resolved,
    ordered: bool,
    now: MonotonicNanos,
) -> Expectation {
    if !ordered {
        return Expectation::Reject(ErrorKind::AuthorityDenied);
    }
    match event {
        Resolved::Submit(intent) => expected_submit(model, intent),
        Resolved::Persisted(intent) => expected_persisted(model, intent),
        Resolved::Confirmed(command_id) => expected_confirmed(model, command_id),
        Resolved::TimedOut(command_id) => expected_timed_out(model, command_id),
        Resolved::Tick => expected_tick(model, now),
    }
}

fn expected_submit(model: &Model, intent: Intent) -> Expectation {
    if !model.authority() {
        return Expectation::Reject(ErrorKind::InterlockHalted);
    }
    match model.commands.get(&intent.command_id.as_u64()) {
        Some(command) if command.intent == intent => Expectation::Accept(Vec::new()),
        Some(_) => Expectation::Reject(ErrorKind::IntentMismatch),
        None if intent.step_mm.as_u32() > SINGLE_STEP_MM_MAX => {
            Expectation::Reject(ErrorKind::Domain)
        }
        None if !has_outbox_room(model) => Expectation::Reject(ErrorKind::OutboxFull),
        None if model.commands.len() >= usize::try_from(SLOTS_MAX).unwrap_or(usize::MAX) => {
            Expectation::Reject(ErrorKind::Domain)
        }
        None => Expectation::Accept(vec![OutboundCommand::PersistIntent(intent)]),
    }
}

fn expected_persisted(model: &Model, intent: Intent) -> Expectation {
    if !model.authority() {
        return Expectation::Reject(ErrorKind::InterlockHalted);
    }
    match model.commands.get(&intent.command_id.as_u64()) {
        None => Expectation::Reject(ErrorKind::UnknownCommand),
        Some(command) if command.intent != intent => Expectation::Reject(ErrorKind::IntentMismatch),
        Some(command) if command.phase == Phase::Submitted && !has_outbox_room(model) => {
            Expectation::Reject(ErrorKind::OutboxFull)
        }
        Some(command) if command.phase == Phase::Submitted => {
            Expectation::Accept(vec![OutboundCommand::DispatchReady {
                command_id: intent.command_id,
            }])
        }
        Some(_) => Expectation::Reject(ErrorKind::Domain),
    }
}

fn expected_confirmed(model: &Model, command_id: CommandId) -> Expectation {
    match model
        .commands
        .get(&command_id.as_u64())
        .map(|command| command.phase)
    {
        None => Expectation::Reject(ErrorKind::UnknownCommand),
        Some(Phase::Dispatched | Phase::Ambiguous) => Expectation::Accept(Vec::new()),
        Some(_) => Expectation::Reject(ErrorKind::Domain),
    }
}

fn expected_timed_out(model: &Model, command_id: CommandId) -> Expectation {
    match model
        .commands
        .get(&command_id.as_u64())
        .map(|command| command.phase)
    {
        None => Expectation::Reject(ErrorKind::UnknownCommand),
        Some(Phase::Dispatched) if !has_outbox_room(model) => {
            Expectation::Reject(ErrorKind::OutboxFull)
        }
        Some(Phase::Dispatched) => {
            Expectation::Accept(vec![OutboundCommand::ReconcileExternal { command_id }])
        }
        Some(_) => Expectation::Reject(ErrorKind::Domain),
    }
}

/// Predict one tick: renewal first, then a bounded rotating slice of reconciliation queries.
///
/// Mirrors the engine pacing contract: the watchdog renewal is reserved before any query, and
/// only entries examined by an accepted tick advance the model cursor.
fn expected_tick(model: &mut Model, now: MonotonicNanos) -> Expectation {
    let entry_count = u32::try_from(model.commands.len()).unwrap_or(u32::MAX);
    let start = if entry_count == 0 {
        0
    } else {
        model.tick_cursor.checked_rem(entry_count).unwrap_or(0)
    };
    let available =
        u32::try_from(OUTBOX_CAPACITY.saturating_sub(model.outbox.len())).unwrap_or(u32::MAX);
    let renewal = (!model.halted).then_some(OutboundCommand::RenewWatchdog { now_mono_ns: now });
    let reserved = u32::from(renewal.is_some());
    if reserved > available {
        return Expectation::Reject(ErrorKind::OutboxFull);
    }
    let budget = available.saturating_sub(reserved);
    let mut effects: Vec<OutboundCommand> = Vec::new();
    if let Some(renewal) = renewal {
        effects.push(renewal);
    }
    let mut index = start;
    let mut emitted = 0_u32;
    let ordered = model
        .commands
        .keys()
        .copied()
        .cycle()
        .skip(usize::try_from(start).unwrap_or(0))
        .take(usize::try_from(entry_count).unwrap_or(0));
    for command_id in ordered {
        if emitted >= budget {
            break;
        }
        let last = entry_count.saturating_sub(1);
        index = if index >= last {
            0
        } else {
            index.saturating_add(1)
        };
        if model
            .commands
            .get(&command_id)
            .is_some_and(|command| command.phase == Phase::Ambiguous)
        {
            emitted = emitted.saturating_add(1);
            effects.push(OutboundCommand::ReconcileExternal {
                command_id: command_id_of(command_id),
            });
        }
    }
    model.tick_cursor = index;
    Expectation::Accept(effects)
}

/// Predict the outcome of one claim from the model alone.
fn expected_claim(model: &Model, raw_id: u64, ordered: bool) -> Expectation {
    if !ordered {
        return Expectation::Reject(ErrorKind::AuthorityDenied);
    }
    if !model.authority() {
        return Expectation::Reject(ErrorKind::InterlockHalted);
    }
    match model.commands.get(&raw_id).map(|command| command.phase) {
        None => Expectation::Reject(ErrorKind::UnknownCommand),
        Some(Phase::Durable) => Expectation::Accept(Vec::new()),
        Some(_) => Expectation::Reject(ErrorKind::Domain),
    }
}

/// Commit the model transition for an accepted event, then audit its effects.
fn apply_step(
    model: &mut Model,
    event: Resolved,
    effects: &[OutboundCommand],
) -> Result<(), TestCaseError> {
    match event {
        Resolved::Submit(intent) => {
            model
                .commands
                .entry(intent.command_id.as_u64())
                .or_insert(ModelCommand {
                    intent,
                    phase: Phase::Submitted,
                });
        }
        Resolved::Persisted(intent) => {
            let command = model
                .commands
                .get_mut(&intent.command_id.as_u64())
                .expect("accepted acknowledgement tracks its command");
            command.phase = Phase::Durable;
        }
        Resolved::Confirmed(command_id) => {
            let sealed = model.commands.remove(&command_id.as_u64());
            assert!(sealed.is_some(), "accepted confirmation tracks its command");
        }
        Resolved::TimedOut(command_id) => {
            let command = model
                .commands
                .get_mut(&command_id.as_u64())
                .expect("accepted timeout tracks its command");
            command.phase = Phase::Ambiguous;
        }
        Resolved::Tick => {}
    }
    audit_effects(model, effects)?;
    model.outbox.extend_from_slice(effects);
    Ok(())
}

/// Assert each accepted effect is backed by the model's post-transition safety state.
fn audit_effects(model: &Model, effects: &[OutboundCommand]) -> Result<(), TestCaseError> {
    for effect in effects {
        match effect {
            OutboundCommand::PersistIntent(intent) => {
                prop_assert_eq!(
                    model
                        .commands
                        .get(&intent.command_id.as_u64())
                        .map(|command| (command.phase, command.intent)),
                    Some((Phase::Submitted, *intent))
                );
            }
            OutboundCommand::DispatchReady { command_id } => {
                prop_assert_eq!(
                    model
                        .commands
                        .get(&command_id.as_u64())
                        .map(|command| command.phase),
                    Some(Phase::Durable),
                    "DispatchReady requires a durable intent"
                );
            }
            OutboundCommand::ReconcileExternal { command_id } => {
                prop_assert_eq!(
                    model
                        .commands
                        .get(&command_id.as_u64())
                        .map(|command| command.phase),
                    Some(Phase::Ambiguous)
                );
            }
            OutboundCommand::RenewWatchdog { .. } => {
                prop_assert!(!model.halted, "renewal is emitted only outside a halt");
            }
        }
    }
    Ok(())
}

/// Execute one event step and compare the engine against the model.
fn check_step(
    engine: &mut Engine,
    model: &mut Model,
    now_ns: u64,
    event: Event,
    outbox: &mut Outbox,
) -> Result<(), TestCaseError> {
    let now = MonotonicNanos::new(now_ns);
    let was_halted = model.halted;
    let last_time = model.last_time;
    let ordered = model.observe(now_ns);
    let resolved = event.resolve(model);
    let expectation = expected_step(model, resolved, ordered, now);
    let state_before = engine.state_bytes();
    let result = engine.step(now, resolved.inbound(), outbox);
    match (result, expectation) {
        (Ok(()), Expectation::Accept(expected)) => {
            apply_step(model, resolved, &expected)?;
            prop_assert_eq!(outbox.as_slice(), model.outbox.as_slice());
        }
        (Err(error), Expectation::Reject(kind)) => {
            prop_assert_eq!(error.kind(), kind);
            prop_assert_eq!(
                outbox.as_slice(),
                model.outbox.as_slice(),
                "rejected step preserves the outbox prefix"
            );
            if now_ns == last_time && model.halted == was_halted {
                prop_assert_eq!(engine.state_bytes(), state_before);
            }
        }
        (Ok(()), Expectation::Reject(kind)) => {
            prop_assert!(false, "engine accepted but model expected {kind:?}");
        }
        (Err(error), Expectation::Accept(expected)) => {
            prop_assert!(
                false,
                "engine rejected with {:?} but model expected {expected:?}",
                error.kind()
            );
        }
    }
    Ok(())
}

/// Execute one permit claim and compare the engine against the model.
fn check_claim(
    engine: &mut Engine,
    model: &mut Model,
    now_ns: u64,
    raw_id: u64,
) -> Result<(), TestCaseError> {
    let now = MonotonicNanos::new(now_ns);
    let was_halted = model.halted;
    let last_time = model.last_time;
    let ordered = model.observe(now_ns);
    let expectation = expected_claim(model, raw_id, ordered);
    let state_before = engine.state_bytes();
    let result = engine.claim_dispatch(now, command_id_of(raw_id));
    match (result, expectation) {
        (Ok(permit), Expectation::Accept(_)) => {
            let command = model
                .commands
                .get(&raw_id)
                .expect("permit requires a tracked command");
            prop_assert!(model.lease_active(now_ns), "permit requires a live lease");
            prop_assert_eq!(command.phase, Phase::Durable);
            prop_assert_eq!(permit.consume(now), Ok(command.intent));
            let tracked = model
                .commands
                .get_mut(&raw_id)
                .expect("permit requires a tracked command");
            tracked.phase = Phase::Dispatched;
        }
        (Err(error), Expectation::Reject(kind)) => {
            prop_assert_eq!(error.kind(), kind);
            if now_ns == last_time && model.halted == was_halted {
                prop_assert_eq!(engine.state_bytes(), state_before);
            }
        }
        (Ok(_permit), Expectation::Reject(kind)) => {
            prop_assert!(false, "claim accepted but model expected {kind:?}");
        }
        (Err(error), Expectation::Accept(_)) => {
            prop_assert!(
                false,
                "claim rejected with {:?} but model expected a permit",
                error.kind()
            );
        }
    }
    Ok(())
}

/// Execute one generated action, then assert the cross-cutting invariants.
fn check_action(
    engine: &mut Engine,
    model: &mut Model,
    now_ns: u64,
    action: Action,
    outbox: &mut Outbox,
) -> Result<(), TestCaseError> {
    match action {
        Action::Step { event, .. } => check_step(engine, model, now_ns, event, outbox)?,
        Action::Claim { command_id, .. } => check_claim(engine, model, now_ns, command_id)?,
        Action::Drain { .. } => {
            outbox.clear();
            model.outbox.clear();
        }
    }
    prop_assert_eq!(outbox.as_slice(), model.outbox.as_slice());
    prop_assert!(outbox.as_slice().len() <= OUTBOX_CAPACITY);
    prop_assert_eq!(engine.mode() == OperatingMode::EmergencyHalt, model.halted);
    Ok(())
}

/// Boundary-biased time shift.
fn shift_strategy() -> impl Strategy<Value = Shift> {
    prop_oneof![
        8 => (Just(false), 0_u64..=3),
        1 => (Just(false), Just(LEASE_NS_MAX.saturating_add(1))),
        1 => (Just(true), 1_u64..=3),
    ]
    .prop_map(|(regress, delta_ns)| Shift { regress, delta_ns })
}

/// Command ids across and beyond the slot bound, biased to the first and last slot.
fn command_id_strategy() -> impl Strategy<Value = u64> {
    prop_oneof![
        1 => Just(1_u64),
        1 => Just(u64::from(SLOTS_MAX)),
        2 => u64::from(SLOTS_MAX).saturating_add(1)..=u64::from(SLOTS_MAX).saturating_mul(2),
        4 => 1_u64..=u64::from(SLOTS_MAX),
    ]
}

/// Step values biased to the policy boundaries.
fn step_strategy() -> impl Strategy<Value = u32> {
    prop_oneof![
        1 => Just(0_u32),
        1 => Just(SINGLE_STEP_MM_MAX),
        1 => Just(SINGLE_STEP_MM_MAX.saturating_add(1)),
        4 => 0_u32..=STEP_MM_GENERATED_MAX,
    ]
}

/// Intent source, including recorded and mismatched replays.
fn intent_source_strategy() -> impl Strategy<Value = IntentSource> {
    prop_oneof![
        Just(IntentSource::Explicit),
        Just(IntentSource::Recorded),
        Just(IntentSource::Mismatched),
    ]
}

/// One bounded inbound event.
fn event_strategy() -> impl Strategy<Value = Event> {
    prop_oneof![
        4 => intent_strategy().prop_map(|(command_id, source, step_mm, hash_byte)| Event::Submit {
            command_id,
            source,
            step_mm,
            hash_byte,
        }),
        4 => intent_strategy().prop_map(|(command_id, source, step_mm, hash_byte)| Event::Persisted {
            command_id,
            source,
            step_mm,
            hash_byte,
        }),
        2 => command_id_strategy().prop_map(|command_id| Event::Confirmed { command_id }),
        2 => command_id_strategy().prop_map(|command_id| Event::TimedOut { command_id }),
        2 => Just(Event::Tick),
    ]
}

/// Intent payload: bounded id, source, step and digest byte.
fn intent_strategy() -> impl Strategy<Value = (u64, IntentSource, u32, u8)> {
    (
        command_id_strategy(),
        intent_source_strategy(),
        step_strategy(),
        any::<u8>(),
    )
}

/// Build a bounded intent for one command id.
fn intent_of(command_id: u64, step_mm: u32) -> Intent {
    Intent {
        command_id: command_id_of(command_id),
        step_mm: Millimeters::try_new(step_mm).expect("generator stays within the travel bound"),
        command_hash: Digest::new([0; 32]),
    }
}

/// The arena-exhaustion oracle branch is reachable once ids extend past `SLOTS_MAX`.
#[test]
fn submit_beyond_slot_capacity_predicts_domain_rejection() {
    let mut model = Model::armed(ARMED_AT_NS, LEASE_NS_MAX);
    for raw in 1..=u64::from(SLOTS_MAX) {
        model.commands.insert(
            raw,
            ModelCommand {
                intent: intent_of(raw, 1),
                phase: Phase::Durable,
            },
        );
    }
    let overflow = intent_of(u64::from(SLOTS_MAX).saturating_add(1), 1);
    assert_eq!(
        expected_submit(&model, overflow),
        Expectation::Reject(ErrorKind::Domain)
    );
}

/// One bounded action.
fn action_strategy() -> impl Strategy<Value = Action> {
    prop_oneof![
        5 => (shift_strategy(), event_strategy())
            .prop_map(|(shift, event)| Action::Step { shift, event }),
        2 => (shift_strategy(), command_id_strategy())
            .prop_map(|(shift, command_id)| Action::Claim { shift, command_id }),
        1 => shift_strategy().prop_map(|shift| Action::Drain { shift }),
    ]
}

/// Proptest configuration: no failure file, the `ci` case floor.
fn config() -> ProptestConfig {
    ProptestConfig {
        failure_persistence: None,
        cases: CASES,
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config())]

    /// `[VER-04]` Every generated event sequence preserves the engine safety model.
    #[test]
    fn engine_safety_model_holds(actions in prop::collection::vec(action_strategy(), 1..=24)) {
        let mut engine = Engine::new(
            EngineConfig::try_new(SLOTS_MAX, LEASE_NS_MAX).expect("bounded engine config"),
        );
        engine
            .arm_nominal(MonotonicNanos::new(ARMED_AT_NS))
            .expect("valid initial arm");
        let mut model = Model::armed(ARMED_AT_NS, LEASE_NS_MAX);
        let mut outbox = Outbox::with_capacity_exact(OUTBOX_CAPACITY);
        let mut now_ns = ARMED_AT_NS;
        for action in actions {
            now_ns = action.shift().apply(now_ns);
            check_action(&mut engine, &mut model, now_ns, action, &mut outbox)?;
        }
    }
}
