//! Concrete non-generic Sans-IO control kernel (`[INV-ENG-01]`, `[INV-ENG-02]`).

use demo_core::{
    CommandId, Digest, Effect, LifecycleEvent, LifecycleState, Millimeters, MonotonicNanos,
    command::transition, policy::evaluate_admission,
};
use demo_ports::{InboundEvent, OutboundCommand, Outbox};

use crate::config::EngineConfig;
use crate::error::{Error, ErrorKind};
use crate::interlock::OperatingMode;
use crate::reconcile::queue_ambiguous_queries;
use crate::state::{EngineState, TrackedCommand};

/// Concrete synchronous Sans-IO actuation engine (zero generic port parameters).
#[derive(Debug)]
pub struct Engine {
    config: EngineConfig,
    mode: OperatingMode,
    state: EngineState,
}

impl Engine {
    /// Construct a control engine booted in [`OperatingMode::SafeHold`] until explicitly armed.
    #[must_use]
    pub fn new(config: EngineConfig) -> Self {
        Self {
            config,
            mode: OperatingMode::SafeHold,
            state: EngineState::with_capacity(config.active_slots_max()),
        }
    }

    /// Arm the engine into [`OperatingMode::Nominal`] after startup checks pass.
    pub fn arm_nominal(&mut self) {
        self.mode = OperatingMode::Nominal;
    }

    /// Transition into [`OperatingMode::EmergencyHalt`].
    pub fn halt(&mut self) {
        self.mode = OperatingMode::EmergencyHalt;
    }

    /// Inspect current operating mode.
    #[must_use]
    pub const fn mode(&self) -> OperatingMode {
        self.mode
    }

    /// Inspect configured watchdog lease ceiling in nanoseconds.
    #[must_use]
    pub const fn watchdog_lease_ns_max(&self) -> u64 {
        self.config.watchdog_lease_ns_max()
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
        match input {
            InboundEvent::SubmitActuation {
                command_id,
                step_mm,
                command_hash,
            } => self.handle_submit(command_id, step_mm, command_hash, outbox),
            InboundEvent::IntentPersisted { command_id } => {
                self.handle_persisted(command_id, now_mono_ns, outbox)
            }
            InboundEvent::BusConfirmed { command_id } => {
                self.handle_confirmed(command_id, now_mono_ns)
            }
            InboundEvent::BusTimedOut { command_id } => {
                self.handle_timeout(command_id, now_mono_ns, outbox)
            }
            InboundEvent::Tick => self.handle_tick(now_mono_ns, outbox),
        }
    }

    fn handle_submit(
        &mut self,
        command_id: CommandId,
        step_mm: Millimeters,
        command_hash: Digest,
        outbox: &mut Outbox,
    ) -> Result<(), Error> {
        if !self.mode.permits_actuation() {
            return Err(Error::new(ErrorKind::InterlockHalted, command_id.as_u64()));
        }
        if self.state.by_id.contains_key(&command_id) {
            return Ok(());
        }
        let permit = evaluate_admission(step_mm, command_hash)?;
        let _verified_digest = permit.consume();
        let slot_id = self.state.arena.insert(TrackedCommand {
            command_id,
            step_mm,
            lifecycle: LifecycleState::Pending,
        })?;
        self.state.by_id.insert(command_id, slot_id);
        outbox.push(OutboundCommand::PersistIntent {
            command_id,
            step_mm,
        })?;
        Ok(())
    }

    fn handle_persisted(
        &mut self,
        command_id: CommandId,
        now_mono_ns: MonotonicNanos,
        outbox: &mut Outbox,
    ) -> Result<(), Error> {
        let slot_id = *self
            .state
            .by_id
            .get(&command_id)
            .ok_or_else(|| Error::new(ErrorKind::UnknownCommand, command_id.as_u64()))?;
        let current = *self.state.arena.get(slot_id)?;
        let (next, effect) = transition(
            current.lifecycle,
            LifecycleEvent::PersistCommitted {
                command_id,
                step_mm: current.step_mm,
            },
            now_mono_ns,
        )?;
        self.replace_lifecycle(slot_id, current, next)?;
        if let Some(Effect::TransmitActuation {
            command_id,
            step_mm,
        }) = effect
        {
            outbox.push(OutboundCommand::TransmitBus {
                command_id,
                step_mm,
            })?;
        }
        Ok(())
    }

    fn handle_confirmed(
        &mut self,
        command_id: CommandId,
        now_mono_ns: MonotonicNanos,
    ) -> Result<(), Error> {
        let slot_id = *self
            .state
            .by_id
            .get(&command_id)
            .ok_or_else(|| Error::new(ErrorKind::UnknownCommand, command_id.as_u64()))?;
        let current = *self.state.arena.get(slot_id)?;
        let (next, _effect) =
            transition(current.lifecycle, LifecycleEvent::Confirmed, now_mono_ns)?;
        self.replace_lifecycle(slot_id, current, next)?;
        Ok(())
    }

    fn handle_timeout(
        &mut self,
        command_id: CommandId,
        now_mono_ns: MonotonicNanos,
        outbox: &mut Outbox,
    ) -> Result<(), Error> {
        let slot_id = *self
            .state
            .by_id
            .get(&command_id)
            .ok_or_else(|| Error::new(ErrorKind::UnknownCommand, command_id.as_u64()))?;
        let current = *self.state.arena.get(slot_id)?;
        let (next, effect) = transition(
            current.lifecycle,
            LifecycleEvent::TransportTimeout { command_id },
            now_mono_ns,
        )?;
        self.replace_lifecycle(slot_id, current, next)?;
        if let Some(Effect::QueryAuthoritativeState { command_id }) = effect {
            outbox.push(OutboundCommand::ReconcileExternal { command_id })?;
        }
        Ok(())
    }

    fn handle_tick(
        &mut self,
        now_mono_ns: MonotonicNanos,
        outbox: &mut Outbox,
    ) -> Result<(), Error> {
        let _queued = queue_ambiguous_queries(&self.state, outbox)?;
        if self.mode.permits_watchdog_renewal() {
            outbox.push(OutboundCommand::RenewWatchdog { now_mono_ns })?;
        }
        Ok(())
    }

    fn replace_lifecycle(
        &mut self,
        slot_id: demo_core::SlotId,
        mut record: TrackedCommand,
        next: LifecycleState,
    ) -> Result<(), Error> {
        let _old = self.state.arena.remove(slot_id)?;
        record.lifecycle = next;
        let new_slot = self.state.arena.insert(record)?;
        self.state.by_id.insert(record.command_id, new_slot);
        Ok(())
    }
}
