//! Bounded single-owner telemetry ring with exact drop accounting (`[SEC-06]`).

use std::cell::Cell;
use std::fmt;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel};

use super::policy::OverflowPolicy;
use super::record::{Severity, TelemetryRecord};

/// Hard capacity bound for one telemetry ring (`[SAFE-02]`).
pub const TELEMETRY_CAPACITY_MAX: usize = 4096;

/// Outcome of one non-blocking [`TelemetryRing::emit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmitOutcome {
    /// The record entered the ring with its stamped sequence.
    Accepted(TelemetryRecord),
    /// `CoalesceLatest` evicted the oldest record to retain the newest.
    Coalesced {
        /// Newest record now retained by the ring.
        retained: TelemetryRecord,
        /// Oldest record removed to make room.
        evicted: TelemetryRecord,
    },
    /// `RejectAtIngress` returned the record to the caller unchanged.
    Rejected(TelemetryRecord),
    /// `FailSafeHalt` latched the halt signal and returned the record.
    Halted(TelemetryRecord),
}

/// Cold-path drain result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrainSummary {
    drained: u64,
    dropped: u64,
    halted: bool,
}

impl DrainSummary {
    /// Records formatted by this drain.
    #[must_use]
    pub const fn drained(&self) -> u64 {
        self.drained
    }

    /// Total records shed by the ring up to this drain.
    #[must_use]
    pub const fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Whether the fail-safe halt latch was set when the drain finished.
    #[must_use]
    pub const fn halted(&self) -> bool {
        self.halted
    }
}

/// Bounded telemetry ring whose producer never waits for its drain (`[SEC-06]`).
///
/// [`TelemetryRing::emit`] only performs non-blocking channel operations. A full ring is
/// resolved by the configured [`OverflowPolicy`], and every shed record increments the exact
/// drop counter. Records are `Copy` scalars, so the hot path formats nothing and retires no
/// buffers.
#[derive(Debug)]
pub struct TelemetryRing {
    sender: SyncSender<TelemetryRecord>,
    receiver: Receiver<TelemetryRecord>,
    policy: OverflowPolicy,
    dropped: Cell<u64>,
    halted: Cell<bool>,
    next_sequence: Cell<u64>,
}

impl TelemetryRing {
    /// Create a ring with `capacity` record slots and an explicit overflow policy.
    ///
    /// # Panics
    ///
    /// Panics when `capacity` is zero or exceeds [`TELEMETRY_CAPACITY_MAX`]: both are
    /// startup configuration bugs, not recoverable runtime conditions (`[SAFE-05]`).
    #[must_use]
    pub fn new(capacity: usize, policy: OverflowPolicy) -> Self {
        assert!(
            capacity > 0,
            "telemetry ring capacity must be at least one slot"
        );
        assert!(
            capacity <= TELEMETRY_CAPACITY_MAX,
            "telemetry ring capacity exceeds TELEMETRY_CAPACITY_MAX"
        );
        let (sender, receiver) = sync_channel(capacity);
        Self {
            sender,
            receiver,
            policy,
            dropped: Cell::new(0),
            halted: Cell::new(false),
            next_sequence: Cell::new(1),
        }
    }

    /// Declared overflow policy for this ring.
    #[must_use]
    pub const fn policy(&self) -> OverflowPolicy {
        self.policy
    }

    /// Exact number of records shed since construction.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped.get()
    }

    /// Whether `FailSafeHalt` has latched; callers must transition to a safe state.
    #[must_use]
    pub fn halted(&self) -> bool {
        self.halted.get()
    }

    /// Hot producer path: stamp a record, admit it, and never wait for the drain.
    ///
    /// Only non-blocking operations run here: a full ring, a stalled drain or a
    /// disconnected channel returns an [`EmitOutcome`] immediately (`[SEC-06]`).
    #[must_use]
    pub fn emit(&self, severity: Severity, code: u16, value: u64) -> EmitOutcome {
        let sequence = self.next_sequence.get();
        self.next_sequence.set(sequence.saturating_add(1));
        let record = TelemetryRecord::new(severity, code, value, sequence);
        match self.sender.try_send(record) {
            Ok(()) => EmitOutcome::Accepted(record),
            Err(TrySendError::Full(record)) => self.resolve_overflow(record),
            Err(TrySendError::Disconnected(record)) => self.reject(record),
        }
    }

    /// Cold path: remove every retained record and format it into `output`.
    ///
    /// The producer stays non-blocking while this runs because it never waits on this
    /// consumer. Formatting and any allocation in `output` happen here, off the hot path.
    ///
    /// # Errors
    ///
    /// Propagates [`fmt::Error`] when `output` cannot accept text.
    pub fn drain(&self, output: &mut impl fmt::Write) -> Result<DrainSummary, fmt::Error> {
        let mut drained = 0_u64;
        // `try_iter` is the named non-blocking handler: it stops at `Empty` or `Disconnected`
        // instead of discarding an error variant at a call site ([ERR-03]).
        for record in self.receiver.try_iter() {
            writeln!(output, "{record}")?;
            drained = drained.saturating_add(1);
        }
        Ok(DrainSummary {
            drained,
            dropped: self.dropped(),
            halted: self.halted(),
        })
    }

    /// Resolve a full ring according to the declared policy, counting every shed record.
    fn resolve_overflow(&self, record: TelemetryRecord) -> EmitOutcome {
        match self.policy {
            OverflowPolicy::RejectAtIngress => self.reject(record),
            OverflowPolicy::CoalesceLatest => self.coalesce(record),
            OverflowPolicy::FailSafeHalt => {
                self.halted.set(true);
                self.count_drop();
                EmitOutcome::Halted(record)
            }
        }
    }

    /// Evict exactly the oldest record, then retain the newest one.
    fn coalesce(&self, record: TelemetryRecord) -> EmitOutcome {
        match self.receiver.try_recv() {
            Ok(evicted) => {
                self.count_drop();
                match self.sender.try_send(record) {
                    Ok(()) => EmitOutcome::Coalesced {
                        retained: record,
                        evicted,
                    },
                    Err(TrySendError::Full(record) | TrySendError::Disconnected(record)) => {
                        self.reject(record)
                    }
                }
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => self.reject(record),
        }
    }

    /// Return a record the ring could not retain while counting it as shed.
    fn reject(&self, record: TelemetryRecord) -> EmitOutcome {
        self.count_drop();
        EmitOutcome::Rejected(record)
    }

    /// Monotonic saturating counter: exhaustion keeps the ring bounded and the count honest.
    fn count_drop(&self) {
        self.dropped.set(self.dropped.get().saturating_add(1));
    }
}
