//! SQLite-backed simulated effects. No external bus participates in a transaction.
//!
//! # Invariants
//!
//! - [INV-SQL-01] Each key names one immutable intent and at most one local effect.
//! - [INV-SQL-02] Only a matching, committed intent may produce an effect.
//!
//! # Threat Model
//!
//! The caller supplies a trusted, dedicated database path. A process may die at any write
//! boundary. The digest detects accidental mismatch, not an attacker controlling the file.
//!
//! # Resource Budget
//!
//! Indexed point queries, one immediate transaction per write, bounded lock waits.
//! The operator owns disk capacity and retention.
//!
//! # Design Decisions
//!
//! The receipt row itself is the local effect. Absence therefore proves no local effect
//! committed. This inference would be invalid for a remote service or hardware.

mod codec;
mod config;
mod driver;
mod error;
mod flight;
mod schema;

#[doc(inline)]
pub use codec::{Recovery, canonical_intent};
#[doc(inline)]
pub use driver::Journal;
#[doc(inline)]
pub use flight::{FlightAction, FlightConfig, FlightLog, FlightSession};
