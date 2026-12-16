//! Bounded non-blocking telemetry ring and explicit overflow taxonomy (`[SEC-06]`, `[MEM-10]`).
//!
//! # Glossary
//!
//! - **Record**: a fixed-size [`TelemetryRecord`] carrying severity, code, value and a
//!   monotonic sequence stamped at admission.
//! - **Ring**: the bounded channel plus drop accounting that retains records until a cold
//!   [`TelemetryRing::drain`] formats them.
//! - **Drop**: a record that left the ring without being drained; every drop is counted once.
//!
//! # Invariants
//!
//! - `[INV-TELEMETRY-01]`: [`TelemetryRing::emit`] never blocks, even when the ring is full or
//!   the drain is stalled.
//! - `[INV-TELEMETRY-02]`: Every emitted record is either drained or counted as dropped:
//!   `emitted == drained + dropped`.
//! - `[INV-TELEMETRY-03]`: Under [`OverflowPolicy::FailSafeHalt`] a full ring latches
//!   [`TelemetryRing::halted`] and returns the record; nothing is silently discarded.
//! - `[HAZ-TELEMETRY-01]`: A full ring sheds records; controlled by `[INV-TELEMETRY-02]` exact
//!   drop accounting, which keeps the loss visible and bounded.
//!
//! # Threat Model
//!
//! A stalled or slow drain, a burst on the hot control thread, and a full ring are the
//! credible faults. The hot path formats nothing and owns no heap payload: records are `Copy`
//! scalars, so a stalled consumer can only cost records (counted), never latency.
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
//!   tail indices and is forbidden here (`unsafe_code = "forbid"`). std's channel may take a
//!   short internal lock, but it can never block the producer on the consumer.
//! - The ring is single-owner (one producer thread plus a cold drain that borrows it), so
//!   counters are `Cell` values, not atomics. `Receiver` is `!Sync`; a deployment that drains
//!   on another thread moves the ring there instead of sharing `&TelemetryRing`.

mod policy;
mod record;
mod ring;

#[cfg(test)]
mod tests;

pub use policy::OverflowPolicy;
pub use record::{Severity, TelemetryRecord};
pub use ring::{DrainSummary, EmitOutcome, TELEMETRY_CAPACITY_MAX, TelemetryRing};
