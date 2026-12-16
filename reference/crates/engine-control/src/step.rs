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
use crate::state::{EngineState, TrackedCommand};

/// Concrete synchronous Sans-IO actuation engine (zero generic port parameters).
#[derive(Debug)]
pub struct Engine {
    config: EngineConfig,
    mode: OperatingMode,
    state: EngineState,
    lease: Option<WatchdogLease>,
    last_time: MonotonicNanos,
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
            state: EngineState::with_capacity(config.active_slots_max()),
        }
    }

    /// Record the initial confirmed lease after startup checks. A renewal request
    /// alone cannot extend authority. A halted instance cannot be rearmed.
    ///
    /// # Errors
    ///
    /// Rejects repeated arming, a regressing clock or deadline overflow.
    pub fn arm_nominal(&mut self, now: MonotonicNanos) -> Result<(), Error> {
        if self.mode != OperatingMode::SafeHold || now < self.last_time {
            return Err(Error::new(ErrorKind::AuthorityDenied, now.as_u64()));
        }
        self.lease = Some(WatchdogLease::confirmed(now, self.watchdog_lease_ns_max())?);
        self.last_time = now;
        self.mode = OperatingMode::Nominal;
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

    /// Inspect configured watchdog lease ceiling in nanoseconds.
    #[must_use]
    pub const fn watchdog_lease_ns_max(&self) -> u64 {
        self.config.watchdog_lease_ns_max()
    }

    /// Canonical state snapshot for flight-recorder replay (`[FSM-05]`).
    ///
    /// The encoding is versioned, big-endian and ordered by command ID, so two
    /// processes with the same event history produce identical bytes.
    #[must_use]
    pub fn state_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&[1, mode_tag(self.mode)]);
        out.extend_from_slice(&self.last_time.as_u64().to_be_bytes());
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
            match self.state.arena.get(*slot) {
                Ok(record) => {
                    out.extend_from_slice(&record.intent.step_mm.as_u32().to_be_bytes());
                    out.extend_from_slice(record.intent.command_hash.as_bytes());
                    out.push(lifecycle_tag(record.lifecycle));
                    out.push(u8::from(record.permit.is_some()));
                }
                Err(_) => out.push(0xFF),
            }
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
                let record = Self::record(&mut self.state, command_id)?;
                let (next, _effect) =
                    transition(record.lifecycle, LifecycleEvent::Confirmed, now_mono_ns)?;
                record.lifecycle = next;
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
                queue_tick(&self.state, outbox, renewal)?;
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
