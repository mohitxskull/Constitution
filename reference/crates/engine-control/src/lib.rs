//! Concrete synchronous Sans-IO actuation control engine (`L2b`).
//!
//! # Invariants
//!
//! - `[INV-ENG-01]`: Persist-before-effect — [`demo_ports::OutboundCommand::DispatchReady`] is
//!   emitted only after [`demo_ports::InboundEvent::IntentPersisted`] confirms durable storage.
//! - `[INV-ENG-02]`: Watchdog renewals emit only when [`OperatingMode`] is not halted.
//!
//! - `[INV-ENG-03]`: Capacity errors preserve the prior outbox and command lifecycle.
//!   Observed time and safety revocations never roll back.
//! - `[INV-ENG-04]`: [`Engine::claim_dispatch`] releases one permit per matching durable
//!   intent only during a live lease and before any halt.
//!
//! # Threat Model
//!
//! Duplicate commands, out-of-order bus ACKs, and stale ticks are handled deterministically using
//! bounded ordered structures (`BTreeMap` + [`demo_core::FixedArena`]).
//!
//! # Resource Budget
//!
//! The arena is bounded. The ordered index may allocate on insertion.
//!
//! # Design Decisions
//!
//! - [`Engine`] is a concrete non-generic Sans-IO struct taking `MonotonicNanos` by value and
//!   emitting intents into a pre-allocated [`demo_ports::Outbox`]. Rejected alternative: embedding
//!   storage/bus traits inside [`Engine`], which blocks zero-mock deterministic simulation.

pub(crate) mod config;
pub(crate) mod error;
pub(crate) mod interlock;
pub(crate) mod reconcile;
pub(crate) mod state;
pub(crate) mod step;

#[doc(inline)]
pub use config::EngineConfig;
#[doc(inline)]
pub use error::{Error, ErrorKind};
#[doc(inline)]
pub use interlock::OperatingMode;
#[doc(inline)]
pub use reconcile::{is_ambiguous, queue_ambiguous_queries};
#[doc(inline)]
pub use state::{EngineState, TrackedCommand};
#[doc(inline)]
pub use step::Engine;
