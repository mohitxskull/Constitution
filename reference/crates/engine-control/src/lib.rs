//! Concrete synchronous Sans-IO actuation control engine (`L2b`).
//!
//! # Invariants
//!
//! - `[INV-ENG-01]`: Persist-before-effect — [`demo_ports::OutboundCommand::TransmitBus`] is
//!   emitted only after [`demo_ports::InboundEvent::IntentPersisted`] confirms durable storage.
//! - `[INV-ENG-02]`: Watchdog renewals emit only when [`interlock::OperatingMode`] is not halted.
//!
//! # Threat Model
//!
//! Duplicate commands, out-of-order bus ACKs, and stale ticks are handled deterministically using
//! bounded ordered structures (`BTreeMap` + [`demo_core::FixedArena`]).
//!
//! # Resource Budget
//!
//! Zero dynamic heap allocations on hot [`Engine::step`] ticks once initialized.

pub mod config;
pub mod error;
pub mod interlock;
pub mod reconcile;
pub mod state;
pub mod step;

#[doc(inline)]
pub use config::EngineConfig;
#[doc(inline)]
pub use error::{Error, ErrorKind};
#[doc(inline)]
pub use interlock::OperatingMode;
#[doc(inline)]
pub use step::Engine;
