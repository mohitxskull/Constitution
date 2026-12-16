//! Append-only flight journal of engine inputs, sealed with the final state.
//!
//! # Invariants
//!
//! - `[INV-FLIGHT-01]`: Actions are numbered contiguously and never change.
//! - `[INV-FLIGHT-02]`: A session is replayable only after one terminal seal.
//!
//! # Threat Model
//!
//! The operator chooses the database path. Truncated, mixed or altered journals
//! are rejected. The seal detects divergence; it is not a forgery-proof signature.

mod codec;
mod driver;

#[cfg(test)]
mod tests;

pub use codec::FlightAction;
pub use driver::{FlightConfig, FlightLog, FlightSession};
