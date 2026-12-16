//! Concrete inbound event values delivered to `L2b` Sans-IO engines.

use demo_core::{CommandId, Digest, Millimeters};

/// Closed set of sequenced events entering `L2b` Sans-IO kernels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboundEvent {
    /// Operator or client submitted a validated actuation intent.
    SubmitActuation {
        /// Unique idempotency command identifier.
        command_id: CommandId,
        /// Requested physical displacement.
        step_mm: Millimeters,
        /// Canonical command digest.
        command_hash: Digest,
    },
    /// Durable storage committed the pending intent.
    IntentPersisted {
        /// Command identifier committed to storage.
        command_id: CommandId,
    },
    /// External hardware bus confirmed completion.
    BusConfirmed {
        /// Command identifier confirmed externally.
        command_id: CommandId,
    },
    /// External hardware bus timed out or returned an ambiguous ACK.
    BusTimedOut {
        /// Command identifier requiring reconciliation.
        command_id: CommandId,
    },
    /// Periodic monotonic tick for watchdog and deadline evaluation.
    Tick,
}
