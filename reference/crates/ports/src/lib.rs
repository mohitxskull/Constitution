//! Synchronous boundary envelopes, adapter driver contracts, and horizontal capability ports (`L1`).
//!
//! # Resource Budget
//!
//! Pre-allocated [`Outbox`] buffers reuse capacity across ticks with zero per-step heap growth.
//! Outbox overflow is reject-at-ingress: a full buffer returns `Transient` without changing its
//! prefix, and drained batches are bounded ([MEM-10]).
//!
//! # Threat Model
//!
//! All external adapter outcomes classify exhaustively into [`PortErrorKind`] without collapsing
//! unknown responses into success or rejection.
//!
//! # Design Decisions
//!
//! - Boundary traits remain synchronous and proc-macro-free so `L2b` engines compile once without
//!   monomorphization or async runtime coupling. Rejected alternative: generic `Engine<S, B, C>`
//!   with async traits, which explodes LLVM compile times and prevents pure DST.

pub(crate) mod bus;
pub(crate) mod crypto;
pub(crate) mod entropy;
pub(crate) mod error;
pub(crate) mod event;
pub(crate) mod outbox;
pub(crate) mod store;

#[doc(inline)]
pub use bus::ActuationBus;
#[doc(inline)]
pub use crypto::SignatureVerifier;
#[doc(inline)]
pub use entropy::Entropy;
#[doc(inline)]
pub use error::{Error, PortErrorKind};
#[doc(inline)]
pub use event::InboundEvent;
#[doc(inline)]
pub use outbox::{OutboundCommand, Outbox, Vacancy};
#[doc(inline)]
pub use store::IntentStore;
