//! Pre-allocated outbound effect sink emitted by `L2b` engines.

use demo_core::{CommandId, Intent, MonotonicNanos};

use crate::error::{Error, PortErrorKind};

/// Closed set of outbound commands emitted by an engine step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutboundCommand {
    /// Persist a durable intent record prior to external side effects.
    PersistIntent(Intent),
    /// A notification only. The owner must claim authority immediately before transmission.
    DispatchReady {
        /// Command identifier awaiting handoff.
        command_id: CommandId,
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

/// Maximum size of one outbound command in bytes (`[MEM-09]`).
const OUTBOUND_COMMAND_BYTES_MAX: usize = 64;
const _: () = assert!(
    core::mem::size_of::<OutboundCommand>() <= OUTBOUND_COMMAND_BYTES_MAX,
    "OutboundCommand exceeds its documented size budget"
);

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

    /// Number of commands this outbox can hold without reallocating.
    #[must_use]
    pub const fn capacity_max(&self) -> usize {
        self.capacity_max
    }

    /// Append one outbound command without heap reallocation.
    ///
    /// # Errors
    ///
    /// Returns [`PortErrorKind::Transient`] if the pre-allocated outbox is full.
    pub fn push(&mut self, command: OutboundCommand) -> Result<(), Error> {
        self.reserve_one()?.commit(command);
        Ok(())
    }

    /// Hold exclusive access to a vacant position until publication or drop.
    ///
    /// # Errors
    ///
    /// Returns a transient error without changing the buffer when full.
    pub fn reserve_one(&mut self) -> Result<Vacancy<'_>, Error> {
        if self.items.len() >= self.capacity_max {
            let cap = u32::try_from(self.capacity_max).unwrap_or(u32::MAX);
            return Err(Error::new(PortErrorKind::Transient, cap));
        }
        Ok(Vacancy(&mut self.items))
    }

    /// Append a batch atomically, retaining the caller's existing prefix on failure.
    ///
    /// # Errors
    ///
    /// Returns the first producer or capacity error.
    pub fn append_batch<E: From<Error>>(
        &mut self,
        items: impl IntoIterator<Item = Result<OutboundCommand, E>>,
    ) -> Result<(), E> {
        let original = self.items.len();
        for item in items {
            if let Err(err) = item.and_then(|command| self.push(command).map_err(E::from)) {
                self.items.truncate(original);
                return Err(err);
            }
        }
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

/// Exclusive reservation. Dropping an unused reservation leaves the buffer untouched.
#[derive(Debug)]
#[must_use]
pub struct Vacancy<'a>(&'a mut Vec<OutboundCommand>);

impl Vacancy<'_> {
    /// Publish exactly one effect using the already checked capacity.
    pub fn commit(self, command: OutboundCommand) {
        self.0.push(command);
    }
}
