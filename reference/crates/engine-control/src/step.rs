//! Concrete non-generic Sans-IO control kernel (`[INV-ENG-01]`, `[INV-ENG-02]`).

use demo_core::{
    CommandId, DispatchPermit, Effect, Intent, LifecycleEvent, LifecycleState, MonotonicNanos,
    WatchdogLease, evaluate_admission, transition,
};
use demo_ports::{InboundEvent, OutboundCommand, Outbox};

use crate::config::EngineConfig;
use crate::error::{Error, ErrorKind};
use crate::interlock::OperatingMode;
use crate::reconcile::queue_tick;
use crate::startup::{PostInputs, StartupReport};
use crate::state::{EngineState, TrackedCommand};

/// Canonical snapshot encoding version; bumped when the field layout changes.
const STATE_ENCODING_VERSION: u8 = 2;

/// Concrete synchronous Sans-IO actuation engine (zero generic port parameters).
#[derive(Debug)]
pub struct Engine {
    config: EngineConfig,
    mode: OperatingMode,
    state: EngineState,
    lease: Option<WatchdogLease>,
    last_time: MonotonicNanos,
    startup: Option<StartupReport>,
    /// Rotating position in the ordered command index for bounded tick reconciliation.
    tick_cursor: u32,
}

impl Engine {
    /// Construct a control engine booted in [`OperatingMode::SafeHold`] until explicitly armed.
    #[must_use]
    pub fn new(config: EngineConfig) -> Self {
        Self {
            config,
            mode: OperatingMode::SafeHold,
            lease: None,
            last_time: MonotonicNanos::new(0),
            startup: None,
            tick_cursor: 0,
            state: EngineState::with_capacity(config.active_slots_max()),
        }
    }

    /// Record the initial confirmed lease after startup checks. A renewal request
    /// alone cannot extend authority. A halted instance cannot be rearmed.
    ///
    /// # Errors
    ///
    /// Rejects a non-`SafeHold` mode, a regressing clock, zero configuration bounds,
    /// mismatched arena/index capacities, or deadline overflow. A rejected arm leaves the
    /// previous [`StartupReport`] unchanged.
    pub fn arm_nominal(&mut self, now: MonotonicNanos) -> Result<(), Error> {
        let outcome = crate::startup::check(PostInputs {
            mode: self.mode,
            now,
            last_time: self.last_time,
            active_slots_max: self.config.active_slots_max(),
            watchdog_lease_ns_max: self.config.watchdog_lease_ns_max(),
            arena_capacity_slots: self.state.arena.capacity_slots(),
            index_capacity_slots: self.state.by_id.capacity_slots(),
        })?;
        self.lease = Some(outcome.lease);
        self.last_time = now;
        self.mode = OperatingMode::Nominal;
        self.startup = Some(outcome.report);
        Ok(())
    }

    /// Transition into [`OperatingMode::EmergencyHalt`].
    pub fn halt(&mut self) {
        self.lease = None;
        self.mode = OperatingMode::EmergencyHalt;
    }

    /// Inspect current operating mode.
    #[must_use]
    pub const fn mode(&self) -> OperatingMode {
        self.mode
    }

    /// Redacted effective-configuration record from the last successful arming.
    #[must_use]
    pub const fn startup_report(&self) -> Option<StartupReport> {
        self.startup
    }

    /// Inspect configured watchdog lease ceiling in nanoseconds.
    #[must_use]
    pub const fn watchdog_lease_ns_max(&self) -> u64 {
        self.config.watchdog_lease_ns_max()
    }

    /// Canonical state snapshot for flight-recorder replay (`[FSM-05]`).
    ///
    /// The encoding is versioned, big-endian and ordered by command ID, so two
    /// processes with the same configuration and event history produce identical
    /// bytes. The effective configuration is bound into the snapshot so replay
    /// detects a tampered session header.
    ///
    /// # Panics
    ///
    /// Panics if the command index references a slot the arena does not hold. That
    /// is internal invariant corruption, not an operational fault, so the process
    /// fail-stops instead of emitting a sentinel byte that could be mistaken for a
    /// valid snapshot (`[SAFE-05]`).
    #[must_use]
    pub fn state_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&[STATE_ENCODING_VERSION, mode_tag(self.mode)]);
        out.extend_from_slice(&self.last_time.as_u64().to_be_bytes());
        out.extend_from_slice(&self.config.active_slots_max().to_be_bytes());
        out.extend_from_slice(&self.config.watchdog_lease_ns_max().to_be_bytes());
        match &self.lease {
            Some(lease) => {
                out.push(1);
                out.extend_from_slice(&lease.start().as_u64().to_be_bytes());
                out.extend_from_slice(&lease.end().as_u64().to_be_bytes());
            }
            None => out.push(0),
        }
        let count = u32::try_from(self.state.by_id.len()).unwrap_or(u32::MAX);
        out.extend_from_slice(&count.to_be_bytes());
        for (id, slot) in self.state.by_id.iter() {
            out.extend_from_slice(&id.as_u64().to_be_bytes());
            let record = self.state.arena.get(*slot);
            assert!(
                record.is_ok(),
                "command index must reference a live arena slot"
            );
            let Ok(record) = record else {
                continue;
            };
            out.extend_from_slice(&record.intent.step_mm.as_u32().to_be_bytes());
            out.extend_from_slice(record.intent.command_hash.as_bytes());
            out.push(lifecycle_tag(record.lifecycle));
            out.push(u8::from(record.permit.is_some()));
        }
        out
    }

    /// Advance deterministic engine state by one sequenced event.
    ///
    /// # Errors
    ///
    /// Returns a typed [`Error`] if the interlock blocks admission, policy denies the command,
    /// the transition is illegal, or `outbox` is full.
    pub fn step(
        &mut self,
        now_mono_ns: MonotonicNanos,
        input: InboundEvent,
        outbox: &mut Outbox,
    ) -> Result<(), Error> {
        self.observe(now_mono_ns)?;
        match input {
            InboundEvent::SubmitActuation(intent) => self.submit(intent, outbox),
            InboundEvent::IntentPersisted(intent) => {
                self.require_authority(intent.command_id)?;
                let record = Self::record(&mut self.state, intent.command_id)?;
                if record.intent != intent {
                    return Err(Error::new(
                        ErrorKind::IntentMismatch,
                        intent.command_id.as_u64(),
                    ));
                }
                let (next, effect) = transition(
                    record.lifecycle,
                    LifecycleEvent::PersistCommitted {
                        command_id: intent.command_id,
                    },
                    now_mono_ns,
                )?;
                let Some(Effect::OfferDispatch { command_id }) = effect else {
                    return Err(Error::new(ErrorKind::Domain, intent.command_id.as_u64()));
                };
                outbox.push(OutboundCommand::DispatchReady { command_id })?;
                record.lifecycle = next;
                Ok(())
            }
            InboundEvent::BusConfirmed { command_id } => {
                {
                    let record = Self::record(&mut self.state, command_id)?;
                    let (next, _effect) =
                        transition(record.lifecycle, LifecycleEvent::Confirmed, now_mono_ns)?;
                    record.lifecycle = next;
                }
                // Confirmation is the only edge into the terminal `Completed` state
                // (`demo_core::command` matrix), and it emits no effect, so the lifecycle is
                // committed before the slot is reclaimed. A non-terminal record is kept.
                self.state.reclaim_terminal(command_id)?;
                Ok(())
            }
            InboundEvent::BusTimedOut { command_id } => {
                let record = Self::record(&mut self.state, command_id)?;
                let (next, effect) = transition(
                    record.lifecycle,
                    LifecycleEvent::TransportTimeout { command_id },
                    now_mono_ns,
                )?;
                let Some(Effect::QueryAuthoritativeState { command_id }) = effect else {
                    return Err(Error::new(ErrorKind::Domain, command_id.as_u64()));
                };
                outbox.push(OutboundCommand::ReconcileExternal { command_id })?;
                record.lifecycle = next;
                Ok(())
            }
            InboundEvent::Tick => {
                let renewal = self
                    .mode
                    .permits_watchdog_renewal()
                    .then_some(OutboundCommand::RenewWatchdog { now_mono_ns });
                queue_tick(&self.state, &mut self.tick_cursor, outbox, renewal)?;
                Ok(())
            }
        }
    }

    /// Claim immediately before calling the synchronous bus. A copied notification
    /// carries no authority. After handoff an uncertain result requires reconciliation.
    ///
    /// # Errors
    ///
    /// Rejects stale time, missing authority, mismatched state and repeated claims.
    pub fn claim_dispatch(
        &mut self,
        now: MonotonicNanos,
        command_id: CommandId,
    ) -> Result<DispatchPermit<'_>, Error> {
        self.observe(now)?;
        self.require_authority(command_id)?;
        let record = Self::record(&mut self.state, command_id)?;
        let (next, _effect) = transition(record.lifecycle, LifecycleEvent::DispatchClaimed, now)?;
        let lease = self
            .lease
            .as_ref()
            .ok_or_else(|| Error::new(ErrorKind::AuthorityDenied, command_id.as_u64()))?;
        let permit = lease.claim(now, &mut record.permit)?;
        record.lifecycle = next;
        Ok(permit)
    }

    fn observe(&mut self, now: MonotonicNanos) -> Result<(), Error> {
        if now < self.last_time {
            self.halt();
            return Err(Error::new(ErrorKind::AuthorityDenied, now.as_u64()));
        }
        self.last_time = now;
        if self.lease.as_ref().is_some_and(|lease| !lease.active(now)) {
            self.halt();
        }
        Ok(())
    }

    fn require_authority(&self, id: CommandId) -> Result<(), Error> {
        if !self.mode.permits_actuation() || self.lease.is_none() {
            return Err(Error::new(ErrorKind::InterlockHalted, id.as_u64()));
        }
        Ok(())
    }

    fn record(state: &mut EngineState, id: CommandId) -> Result<&mut TrackedCommand, Error> {
        let slot = state
            .by_id
            .get(id)
            .ok_or_else(|| Error::new(ErrorKind::UnknownCommand, id.as_u64()))?;
        Ok(state.arena.get_mut(slot)?)
    }

    fn submit(&mut self, intent: Intent, outbox: &mut Outbox) -> Result<(), Error> {
        let id = intent.command_id;
        self.require_authority(id)?;
        if let Some(slot) = self.state.by_id.get(id) {
            return if self.state.arena.get(slot)?.intent == intent {
                Ok(())
            } else {
                Err(Error::new(ErrorKind::IntentMismatch, id.as_u64()))
            };
        }
        let permit = evaluate_admission(intent)?;
        let vacancy = outbox.reserve_one()?;
        let slot = self.state.arena.insert(TrackedCommand {
            intent,
            permit: Some(permit),
            lifecycle: LifecycleState::Pending,
        })?;
        self.state.by_id.insert(id, slot);
        vacancy.commit(OutboundCommand::PersistIntent(intent));
        Ok(())
    }
}

const fn mode_tag(mode: OperatingMode) -> u8 {
    match mode {
        OperatingMode::Nominal => 0,
        OperatingMode::Degraded => 1,
        OperatingMode::SafeHold => 2,
        OperatingMode::EmergencyHalt => 3,
    }
}

const fn lifecycle_tag(state: LifecycleState) -> u8 {
    match state {
        LifecycleState::Pending => 0,
        LifecycleState::Ready => 1,
        LifecycleState::Dispatched => 2,
        LifecycleState::Ambiguous => 3,
        LifecycleState::Completed => 4,
    }
}

#[cfg(test)]
mod tests {
    use demo_core::{
        CommandId, Digest, FixedArena, Intent, LifecycleState, Millimeters, MonotonicNanos,
    };
    use demo_ports::{InboundEvent, Outbox};

    use super::Engine;
    use crate::config::EngineConfig;
    use crate::error::ErrorKind;
    use crate::interlock::OperatingMode;
    use crate::state::active::CommandIndex;
    use crate::state::{EngineState, TrackedCommand};

    #[test]
    fn capacity_mismatch_refuses_arming_and_records_no_report() {
        let mut engine = Engine::new(EngineConfig::try_new(2, 10).expect("config"));
        engine.state = EngineState {
            arena: FixedArena::with_capacity_exact(2),
            by_id: CommandIndex::with_capacity(1),
        };
        let err = engine
            .arm_nominal(MonotonicNanos::new(1))
            .expect_err("mismatched capacities must be rejected");
        assert_eq!(err.kind(), ErrorKind::Domain);
        assert_eq!(engine.mode(), OperatingMode::SafeHold);
        assert!(engine.startup_report().is_none());
    }

    #[test]
    fn state_bytes_bind_effective_configuration() {
        let snapshot = |active_slots_max: u32, watchdog_lease_ns_max: u64| {
            let mut engine = Engine::new(
                EngineConfig::try_new(active_slots_max, watchdog_lease_ns_max).expect("config"),
            );
            engine.arm_nominal(MonotonicNanos::new(1)).expect("arm");
            engine.state_bytes()
        };
        assert_ne!(snapshot(1, 10), snapshot(2, 10));
        assert_ne!(snapshot(1, 10), snapshot(1, 20));
    }

    #[test]
    #[should_panic(expected = "command index must reference a live arena slot")]
    fn state_bytes_fail_stops_on_arena_index_corruption() {
        let mut engine = Engine::new(EngineConfig::try_new(1, 10).expect("config"));
        let intent = Intent {
            command_id: CommandId::try_new(1).expect("id"),
            step_mm: Millimeters::try_new(1).expect("step"),
            command_hash: Digest::new([0; 32]),
        };
        let slot = engine
            .state
            .arena
            .insert(TrackedCommand {
                intent,
                permit: None,
                lifecycle: LifecycleState::Pending,
            })
            .expect("slot");
        engine.state.by_id.insert(intent.command_id, slot);
        engine
            .state
            .arena
            .remove(slot)
            .expect("release corrupted slot");
        let _snapshot = engine.state_bytes();
    }

    /// [INV-ENG-06] A sealed command frees its slot and the reused slot rejects the old handle.
    #[test]
    fn reclaimed_command_reuses_slot_with_a_fresh_generation() {
        let now = MonotonicNanos::new(1);
        let mut engine = Engine::new(EngineConfig::try_new(1, 10).expect("config"));
        engine.arm_nominal(now).expect("arm");
        let mut out = Outbox::with_capacity_exact(1);
        let first = Intent {
            command_id: CommandId::try_new(1).expect("id"),
            step_mm: Millimeters::try_new(1).expect("step"),
            command_hash: Digest::new([1; 32]),
        };
        engine
            .step(now, InboundEvent::SubmitActuation(first), &mut out)
            .expect("submit");
        out.clear();
        engine
            .step(now, InboundEvent::IntentPersisted(first), &mut out)
            .expect("persist");
        out.clear();
        engine
            .claim_dispatch(now, first.command_id)
            .expect("claim")
            .consume(now)
            .expect("live permit");
        let stale = engine.state.by_id.get(first.command_id).expect("tracked");
        engine
            .step(
                now,
                InboundEvent::BusConfirmed {
                    command_id: first.command_id,
                },
                &mut out,
            )
            .expect("seal");
        assert!(engine.state.by_id.get(first.command_id).is_none());
        assert!(engine.state.arena.get(stale).is_err());
        let second = Intent {
            command_id: CommandId::try_new(2).expect("id"),
            ..first
        };
        engine
            .step(now, InboundEvent::SubmitActuation(second), &mut out)
            .expect("released slot admits a new command");
        let fresh = engine.state.by_id.get(second.command_id).expect("tracked");
        assert_ne!(fresh, stale);
        assert!(engine.state.arena.get(stale).is_err());
        assert!(engine.state.arena.get(fresh).is_ok());
    }
}
