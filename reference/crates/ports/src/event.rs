//! Concrete inbound event values delivered to `L2b` Sans-IO engines.

use demo_core::{CommandId, Intent};

/// Closed set of sequenced events entering `L2b` Sans-IO kernels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboundEvent {
    /// Operator or client submitted a validated actuation intent.
    SubmitActuation(Intent),
    /// Storage acknowledged this exact intent.
    IntentPersisted(Intent),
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

/// Maximum size of one inbound event in bytes (`[MEM-09]`).
const INBOUND_EVENT_BYTES_MAX: usize = 64;
const _: () = assert!(
    core::mem::size_of::<InboundEvent>() <= INBOUND_EVENT_BYTES_MAX,
    "InboundEvent exceeds its documented size budget"
);
