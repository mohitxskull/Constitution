//! Append-only flight journal of engine inputs, sealed with the final state.
//!
//! # Invariants
//!
//! - `[INV-FLIGHT-01]`: Actions are numbered contiguously and never change.
//! - `[INV-FLIGHT-02]`: A session is replayable only after one terminal seal.
//! - `[INV-FLIGHT-03]`: Every action and the seal are bound to a keyed audit chain
//!   whose latest checkpoint is the final audit entry.
//!
//! # Threat Model
//!
//! The operator chooses the database path. Truncated, mixed or altered journals
//! are rejected. The keyed HMAC chain detects a rewrite by anyone without the key;
//! it does not yet anchor the checkpoint in an external witness, and a stolen key
//! defeats it.

mod audit;
mod codec;
mod custody;
mod driver;
mod witness;

#[cfg(test)]
mod tests;

pub use audit::AuditKey;
pub use codec::FlightAction;
pub use driver::{FlightConfig, FlightLog, FlightSession};
pub use witness::{AuditWitness, CheckpointWitness, WitnessRecord};

pub(crate) use audit::chain_present;
pub(crate) use driver::verify_links;
