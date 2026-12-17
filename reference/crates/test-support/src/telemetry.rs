//! Bounded non-blocking telemetry ring and explicit overflow taxonomy (`[SEC-06]`, `[MEM-10]`).
//!
//! # Glossary
//!
//! - **Record**: a fixed-size [`TelemetryRecord`] carrying severity, code, value and a
//!   monotonic sequence stamped at admission.
//! - **Ring**: the bounded channel plus drop accounting that retains records until a cold
//!   [`TelemetryDrain::drain`] formats them.
//! - **Producer**: the hot [`TelemetryProducer`] half that stamps and admits records.
//! - **Drain**: the cold [`TelemetryDrain`] half that formats records and retains any record
//!   its sink rejects.
//! - **Drop**: a record that left the ring without being drained; every drop is counted once.
//!
//! # Invariants
//!
//! - `[INV-TELEMETRY-01]`: [`TelemetryProducer::emit`] never blocks, even when the ring is full
//!   or the drain is stalled.
//! - `[INV-TELEMETRY-02]`: Every emitted record is either drained or counted as dropped:
//!   `emitted == drained + dropped`.
//! - `[INV-TELEMETRY-03]`: Under [`OverflowPolicy::FailSafeHalt`] a full ring latches
//!   [`TelemetryProducer::halted`] and returns the record; nothing is silently discarded.
//! - `[INV-TELEMETRY-04]`: A sink error during [`TelemetryDrain::drain`] retains the failed
//!   record and every queued record for the next drain; a sink error is never a drop.
//! - `[HAZ-TELEMETRY-01]`: A full ring sheds records; controlled by `[INV-TELEMETRY-02]` exact
//!   drop accounting, which keeps the loss visible and bounded.
//!
//! # Threat Model
//!
//! A stalled or slow drain, a burst on the hot control thread, and a full ring are the
//! credible faults. The hot path formats nothing and owns no heap payload: records are `Copy`
//! scalars, so a stalled consumer can only cost records (counted), never latency. Splitting the
//! ring moves the drain to a cold thread without sharing any mutable record buffer: the
//! bounded channel owns the records and the counters are atomics.
//!
//! # Resource Budget
//!
//! - One ring holds at most [`TELEMETRY_CAPACITY_MAX`] records of 24 bytes each; capacity is
//!   fixed at construction and every queue operation is bounded (`[SAFE-02]`).
//! - Overflow policy per queue class (`[MEM-10]`): commands and orders use
//!   [`OverflowPolicy::RejectAtIngress`]; sensor and market ticks use
//!   [`OverflowPolicy::CoalesceLatest`]; safety interlock events use
//!   [`OverflowPolicy::FailSafeHalt`].
//! - The producer path allocates nothing and formats nothing; `String` appears only in the
//!   cold drain sink.
//!
//! # Design Decisions
//!
//! - The ring is `std::sync::mpsc::sync_channel`: a bounded `FIFO` whose `try_send` and
//!   `try_recv` never wait for the peer. Rejected alternative: a hand-rolled lock-free
//!   single-producer/single-consumer ring, which needs atomics and `unsafe` for the head and
//!   tail indices and is forbidden here (`unsafe_code = "forbid"`).
//! - [`TelemetryRing::split`] separates the hot producer from the cold drain so the drain can
//!   run on another thread (`[SEC-06]`). Drop, halt and sequence state live in `AtomicU64` /
//!   `AtomicBool` counters shared through `Arc`; `halted` gates the caller's safety transition
//!   and every ordering is `SeqCst` (`[MEM-07]`). Rejected alternative: `Cell` counters, which
//!   are `!Sync` and cannot be read by a drain on another thread.
//! - `CoalesceLatest` must evict the oldest record, so the producer holds a `try_lock` view of
//!   the receiver. The drain holds that lock only while moving one record, never while
//!   formatting. A producer that loses the race retries the non-blocking send and otherwise
//!   rejects the record with exact accounting: it never waits.
//! - The drain keeps the record whose sink write failed in a pending slot and retries it first
//!   on the next drain, so [`std::fmt::Error`] loses nothing. A poisoned receiver lock is
//!   recovered with `into_inner` because its critical section only moves records and cannot
//!   leave the channel inconsistent (`[MEM-12]`).

mod policy;
mod record;
mod ring;

#[cfg(test)]
mod tests;

pub use policy::OverflowPolicy;
pub use record::{Severity, TelemetryRecord};
pub use ring::{
    DrainSummary, EmitOutcome, TELEMETRY_CAPACITY_MAX, TelemetryDrain, TelemetryProducer,
    TelemetryRing,
};
