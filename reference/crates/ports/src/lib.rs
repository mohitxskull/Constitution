//! Synchronous boundary envelopes, adapter driver contracts, and horizontal capability ports (`L1`).
//!
//! # Resource Budget
//!
//! Pre-allocated [`Outbox`] buffers reuse capacity across ticks with zero per-step heap growth.
//!
//! # Threat Model
//!
//! All external adapter outcomes classify exhaustively into [`PortErrorKind`] without collapsing
//! unknown responses into success or rejection.

pub mod bus;
pub mod crypto;
pub mod entropy;
pub mod error;
pub mod event;
pub mod outbox;
pub mod store;

#[doc(inline)]
pub use error::{Error, PortErrorKind};
#[doc(inline)]
pub use event::InboundEvent;
#[doc(inline)]
pub use outbox::{OutboundCommand, Outbox};
