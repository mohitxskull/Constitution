//! Pure zero-dependency domain model (`L0`).
//!
//! # Glossary
//!
//! - **Actuation**: a physical or financial state change authorized by an [`ActuationPermit`].
//! - **Command**: an idempotent intent identified by [`CommandId`] and tracked by [`LifecycleState`].
//! - **Digest**: a 32-byte domain-separated SHA-256 hash represented by [`Digest`].
//! - **Generation**: a monotonically increasing epoch number guarding [`SlotId`] handles.
//! - **Interlock**: a safety gate blocking actuation unless monotonic watchdog leases are live.
//! - **Slot**: a pre-allocated contiguous entry inside [`FixedArena`].
//!
//! # Invariants
//!
//! - `[INV-CORE-01]`: Checked domain arithmetic never silently wraps or overflows ([`Millimeters`],
//!   [`MonotonicNanos`]).
//! - `[INV-CORE-02]`: [`ActuationPermit`] cannot be cloned, copied, or forged outside [`policy`].
//! - `[INV-CORE-03]`: [`SecretKey`] never leaks raw key material through `Debug`.
//! - `[INV-CORE-04]`: [`LifecycleState`] terminal states emit zero further effects.
//!
//! # Threat Model
//!
//! Untrusted callers may replay commands, forge handles, supply overflowing magnitudes, or inspect
//! formatted debug strings. All domain constructors enforce bounds before returning valid types.
//!
//! # Resource Budget
//!
//! Zero heap allocations per [`command::transition`] call; fixed stack frames only.

#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod arena;
pub mod command;
pub mod error;
pub mod id;
pub mod policy;
pub mod time;
pub mod unit;

#[doc(inline)]
pub use arena::{FixedArena, SlotId};
#[doc(inline)]
pub use command::{ActuationPermit, Effect, LifecycleEvent, LifecycleState, SecretKey};
#[doc(inline)]
pub use error::{Error, ErrorKind};
#[doc(inline)]
pub use id::{CommandId, Digest};
#[doc(inline)]
pub use time::MonotonicNanos;
#[doc(inline)]
pub use unit::Millimeters;
