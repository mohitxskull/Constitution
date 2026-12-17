//! Bounded splittable telemetry ring with exact drop accounting (`[SEC-06]`).

use std::cell::Cell;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

use super::policy::OverflowPolicy;
use super::record::{Severity, TelemetryRecord};

/// Hard capacity bound for one telemetry ring (`[SAFE-02]`).
pub const TELEMETRY_CAPACITY_MAX: usize = 4096;

/// Outcome of one non-blocking [`TelemetryProducer::emit`].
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
/// [`TelemetryRing::emit`] and [`TelemetryRing::drain`] form the single-owner view.
/// [`TelemetryRing::split`] separates the hot producer from the cold drain so the drain can
/// run on another thread while the producer keeps emitting.
///
/// A full ring is resolved by the configured [`OverflowPolicy`], and every shed record
/// increments the exact drop counter. Records are `Copy` scalars, so the hot path formats
/// nothing and retires no buffers.
#[derive(Debug)]
pub struct TelemetryRing {
    producer: TelemetryProducer,
    drain: TelemetryDrain,
}

/// Hot half of a split [`TelemetryRing`]: stamps, admits and sheds records without waiting.
///
/// The producer performs only non-blocking channel and atomic operations, so it is safe on a
/// control thread even while the drain is stalled or running on another thread (`[SEC-06]`).
#[derive(Debug)]
pub struct TelemetryProducer {
    sender: SyncSender<TelemetryRecord>,
    receiver: Arc<Mutex<Receiver<TelemetryRecord>>>,
    policy: OverflowPolicy,
    counters: Arc<TelemetryCounters>,
}

/// Cold half of a split [`TelemetryRing`]: formats retained records off the hot path.
///
/// The drain owns a pending slot for the record whose sink write failed, so a [`fmt::Error`]
/// never loses a record: the failed record is retried first by the next drain.
#[derive(Debug)]
pub struct TelemetryDrain {
    receiver: Arc<Mutex<Receiver<TelemetryRecord>>>,
    counters: Arc<TelemetryCounters>,
    pending: Cell<Option<TelemetryRecord>>,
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
        let receiver = Arc::new(Mutex::new(receiver));
        let counters = Arc::new(TelemetryCounters::new());
        Self {
            producer: TelemetryProducer {
                sender,
                receiver: Arc::clone(&receiver),
                policy,
                counters: Arc::clone(&counters),
            },
            drain: TelemetryDrain {
                receiver,
                counters,
                pending: Cell::new(None),
            },
        }
    }

    /// Declared overflow policy for this ring.
    #[must_use]
    pub const fn policy(&self) -> OverflowPolicy {
        self.producer.policy()
    }

    /// Exact number of records shed since construction.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.producer.dropped()
    }

    /// Whether `FailSafeHalt` has latched; callers must transition to a safe state.
    #[must_use]
    pub fn halted(&self) -> bool {
        self.producer.halted()
    }

    /// Hot producer path: stamp a record, admit it, and never wait for the drain.
    ///
    /// Only non-blocking operations run here: a full ring, a stalled drain or a
    /// disconnected channel returns an [`EmitOutcome`] immediately (`[SEC-06]`).
    #[must_use]
    pub fn emit(&self, severity: Severity, code: u16, value: u64) -> EmitOutcome {
        self.producer.emit(severity, code, value)
    }

    /// Cold path: remove every retained record and format it into `output`.
    ///
    /// # Errors
    ///
    /// Propagates [`fmt::Error`] when `output` cannot accept text; the failed record and every
    /// record still queued remain available to a later drain.
    pub fn drain(&self, output: &mut impl fmt::Write) -> Result<DrainSummary, fmt::Error> {
        self.drain.drain(output)
    }

    /// Split the ring into its hot producer and cold drain halves.
    ///
    /// Both halves share the bounded channel and the exact atomic counters, so the drain can
    /// move to another thread without losing accounting (`[SEC-06]`).
    #[must_use]
    pub fn split(self) -> (TelemetryProducer, TelemetryDrain) {
        (self.producer, self.drain)
    }
}

impl TelemetryProducer {
    /// Declared overflow policy for this ring.
    #[must_use]
    pub const fn policy(&self) -> OverflowPolicy {
        self.policy
    }

    /// Exact number of records shed since construction.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.counters.dropped()
    }

    /// Whether `FailSafeHalt` has latched; callers must transition to a safe state.
    #[must_use]
    pub fn halted(&self) -> bool {
        self.counters.halted()
    }

    /// Hot producer path: stamp a record, admit it, and never wait for the drain.
    ///
    /// Only non-blocking operations run here: a full ring, a stalled drain or a
    /// disconnected channel returns an [`EmitOutcome`] immediately (`[SEC-06]`).
    #[must_use]
    pub fn emit(&self, severity: Severity, code: u16, value: u64) -> EmitOutcome {
        let sequence = self.counters.stamp_sequence();
        let record = TelemetryRecord::new(severity, code, value, sequence);
        match self.sender.try_send(record) {
            Ok(()) => EmitOutcome::Accepted(record),
            Err(TrySendError::Full(record)) => self.resolve_overflow(record),
            Err(TrySendError::Disconnected(record)) => self.reject(record),
        }
    }

    /// Resolve a full ring according to the declared policy, counting every shed record.
    fn resolve_overflow(&self, record: TelemetryRecord) -> EmitOutcome {
        match self.policy {
            OverflowPolicy::RejectAtIngress => self.reject(record),
            OverflowPolicy::CoalesceLatest => self.coalesce(record),
            OverflowPolicy::FailSafeHalt => {
                self.counters.latch_halt();
                self.counters.count_drop();
                EmitOutcome::Halted(record)
            }
        }
    }

    /// Evict exactly the oldest record, then retain the newest one.
    ///
    /// The receiver lock is held only while one record is removed, never while formatting.
    /// When the cold drain owns the lock, the producer retries the non-blocking send (the
    /// drain may have freed a slot) and otherwise rejects with exact accounting.
    fn coalesce(&self, record: TelemetryRecord) -> EmitOutcome {
        match self.receiver.try_lock() {
            Ok(receiver) => self.evict_oldest(receiver, record),
            Err(TryLockError::WouldBlock) => self.retry_send(record),
            Err(TryLockError::Poisoned(poisoned)) => {
                self.evict_oldest(poisoned.into_inner(), record)
            }
        }
    }

    /// Remove the oldest retained record and offer the newest one in its place.
    fn evict_oldest(
        &self,
        receiver: MutexGuard<'_, Receiver<TelemetryRecord>>,
        record: TelemetryRecord,
    ) -> EmitOutcome {
        let evicted = receiver.try_recv();
        drop(receiver);
        match evicted {
            Ok(evicted) => {
                self.counters.count_drop();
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

    /// Retry the non-blocking send after losing the coalesce eviction race.
    fn retry_send(&self, record: TelemetryRecord) -> EmitOutcome {
        match self.sender.try_send(record) {
            Ok(()) => EmitOutcome::Accepted(record),
            Err(TrySendError::Full(record) | TrySendError::Disconnected(record)) => {
                self.reject(record)
            }
        }
    }

    /// Return a record the ring could not retain while counting it as shed.
    fn reject(&self, record: TelemetryRecord) -> EmitOutcome {
        self.counters.count_drop();
        EmitOutcome::Rejected(record)
    }
}

impl TelemetryDrain {
    /// Cold path: remove every retained record and format it into `output`.
    ///
    /// A record whose formatting fails is retained in a pending slot and retried first by the
    /// next drain, so a sink error never loses a record. The receiver lock is released before
    /// formatting so the producer only ever contends with a short record move.
    ///
    /// # Errors
    ///
    /// Propagates [`fmt::Error`] when `output` cannot accept text; the failed record and every
    /// record still queued remain available to a later drain.
    pub fn drain(&self, output: &mut impl fmt::Write) -> Result<DrainSummary, fmt::Error> {
        let mut drained = 0_u64;
        if let Some(record) = self.pending.take() {
            drained = self.format_or_retain(output, record, drained)?;
        }
        while let RingRead::Record(record) = self.next_record() {
            drained = self.format_or_retain(output, record, drained)?;
        }
        Ok(DrainSummary {
            drained,
            dropped: self.counters.dropped(),
            halted: self.counters.halted(),
        })
    }

    /// Format one record, or park it in the pending slot when the sink cannot accept it.
    fn format_or_retain(
        &self,
        output: &mut impl fmt::Write,
        record: TelemetryRecord,
        drained: u64,
    ) -> Result<u64, fmt::Error> {
        match writeln!(output, "{record}") {
            Ok(()) => Ok(drained.saturating_add(1)),
            Err(error) => {
                self.pending.set(Some(record));
                Err(error)
            }
        }
    }

    /// Remove one retained record, releasing the receiver lock before any formatting.
    fn next_record(&self) -> RingRead {
        let receiver = match self.receiver.lock() {
            Ok(receiver) => receiver,
            // The critical section only moves records, so a poisoned lock cannot leave the
            // bounded channel inconsistent; recover it instead of failing the cold path.
            Err(poisoned) => poisoned.into_inner(),
        };
        match receiver.try_recv() {
            Ok(record) => RingRead::Record(record),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => RingRead::Exhausted,
        }
    }
}

impl Drop for TelemetryDrain {
    /// Count a pending unformatted record as a drop so dropping the drain hides no loss.
    fn drop(&mut self) {
        if self.pending.get().is_some() {
            self.counters.count_drop();
        }
    }
}

/// One non-blocking read from the retained channel.
enum RingRead {
    /// A retained record is available.
    Record(TelemetryRecord),
    /// The channel is empty, or every producer has disconnected.
    Exhausted,
}

/// Counters shared by the split producer and drain halves.
#[derive(Debug)]
struct TelemetryCounters {
    dropped: AtomicU64,
    halted: AtomicBool,
    next_sequence: AtomicU64,
}

impl TelemetryCounters {
    /// Start with no drops, no halt and the first admission sequence.
    fn new() -> Self {
        Self {
            dropped: AtomicU64::new(0),
            halted: AtomicBool::new(false),
            next_sequence: AtomicU64::new(1),
        }
    }

    /// Exact number of records shed since construction.
    fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::SeqCst)
    }

    /// Whether the fail-safe halt latch is set.
    fn halted(&self) -> bool {
        self.halted.load(Ordering::SeqCst)
    }

    /// Latch the fail-safe halt; the caller transitions to a safe state on every later read.
    fn latch_halt(&self) {
        self.halted.store(true, Ordering::SeqCst);
    }

    /// Monotonic saturating counter: exhaustion keeps the ring bounded and the count honest.
    fn count_drop(&self) {
        let mut current = self.dropped.load(Ordering::SeqCst);
        loop {
            let next = current.saturating_add(1);
            match self.dropped.compare_exchange_weak(
                current,
                next,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_stored) => return,
                Err(observed) => current = observed,
            }
        }
    }

    /// Stamp one admission sequence; saturation keeps the last sequence rather than wrapping.
    fn stamp_sequence(&self) -> u64 {
        let mut current = self.next_sequence.load(Ordering::SeqCst);
        loop {
            let next = current.saturating_add(1);
            match self.next_sequence.compare_exchange_weak(
                current,
                next,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_stored) => return current,
                Err(observed) => current = observed,
            }
        }
    }
}
