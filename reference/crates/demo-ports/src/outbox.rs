//! Pre-allocated outbound effect sink emitted by `L2b` engines.

use demo_core::{CommandId, Millimeters, MonotonicNanos};

use crate::error::{Error, PortErrorKind};

/// Closed set of outbound commands emitted by an engine step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutboundCommand {
    /// Persist a durable intent record prior to external side effects.
    PersistIntent {
        /// Command identifier to persist.
        command_id: CommandId,
        /// Validated displacement magnitude.
        step_mm: Millimeters,
    },
    /// Transmit an authorized actuation command on the hardware bus.
    TransmitBus {
        /// Command identifier being actuated.
        command_id: CommandId,
        /// Validated displacement magnitude.
        step_mm: Millimeters,
    },
    /// Query external authority to resolve an ambiguous command.
    ReconcileExternal {
        /// Command identifier in ambiguous state.
        command_id: CommandId,
    },
    /// Renew the out-of-process monotonic hardware watchdog lease.
    RenewWatchdog {
        /// Timestamp of the healthy tick.
        now_mono_ns: MonotonicNanos,
    },
}

/// Caller-owned pre-allocated effect buffer reused across engine ticks.
#[derive(Debug)]
pub struct Outbox {
    items: Vec<OutboundCommand>,
    capacity_max: usize,
}

impl Outbox {
    /// Pre-allocate fixed capacity once at startup.
    #[must_use]
    pub fn with_capacity_exact(capacity_max: usize) -> Self {
        Self {
            items: Vec::with_capacity(capacity_max),
            capacity_max,
        }
    }

    /// Append one outbound command without heap reallocation.
    ///
    /// # Errors
    ///
    /// Returns [`PortErrorKind::Transient`] if the pre-allocated outbox is full.
    pub fn push(&mut self, command: OutboundCommand) -> Result<(), Error> {
        if self.items.len() >= self.capacity_max {
            let cap = u32::try_from(self.capacity_max).unwrap_or(u32::MAX);
            return Err(Error::new(PortErrorKind::Transient, cap));
        }
        self.items.push(command);
        Ok(())
    }

    /// Borrow accumulated outbound commands.
    #[must_use]
    pub fn as_slice(&self) -> &[OutboundCommand] {
        &self.items
    }

    /// Clear accumulated commands while retaining allocated capacity.
    pub fn clear(&mut self) {
        self.items.clear();
    }
}
