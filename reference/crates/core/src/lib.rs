//! Pure zero-dependency domain model (`L0`).
//!
//! # Glossary
//!
//! - **Actuation**: a physical or financial state change authorized by an [`ActuationPermit`].
//! - **Command**: an idempotent intent identified by [`CommandId`] and tracked by [`LifecycleState`].
//! - **Digest**: a 32-byte domain-separated SHA-256 hash represented by [`Digest`].
//! - **Generation**: a monotonically increasing epoch number guarding [`SlotId`] handles.
//! - **`HsmKeyId`**: an opaque non-zero key handle (`L0` never holds raw key material).
//! - **Interlock**: a safety gate blocking actuation unless monotonic watchdog leases are live.
//! - **Slot**: a pre-allocated contiguous entry inside [`FixedArena`].
//!
//! # Invariants
//!
//! - `[INV-CORE-01]`: Checked domain arithmetic never silently wraps or overflows ([`Millimeters`],
//!   [`MonotonicNanos`]).
//! - `[INV-CORE-02]`: [`ActuationPermit`] cannot be cloned, copied, or forged outside [`policy`].
//! - `[INV-CORE-03]`: [`HsmKeyId`] isolates `L0` from raw secret bytes; volatile zeroization lives in `L2a`.
//! - `[INV-CORE-04]`: [`LifecycleState`] terminal states emit zero further effects.
//! - `[INV-CORE-06]`: Clock domains stay distinct; only [`MonotonicStamp`] orders same-origin
//!   events, and sequence exhaustion never wraps.
//!
//! # Threat Model
//!
//! Untrusted callers may replay commands, forge handles, or supply overflowing magnitudes. All
//! domain constructors enforce bounds before returning valid types.
//!
//! # Resource Budget
//!
//! Zero heap allocations per [`transition`] call; fixed stack frames only.
//!
//! # Design Decisions
//!
//! - `L0` uses `#![cfg_attr(not(test), no_std)]` with empty `[dependencies]` so `rustc` rejects
//!   ambient I/O, wall clocks, and unordered `HashMap` at compile time. Rejected alternative:
//!   convention-only purity under `std`, which drifts silently under pressure.
//! - Raw secret bytes are excluded from `L0` because volatile zeroization requires `unsafe`
//!   (`write_volatile`) provided by the vetted external `zeroize` crate in `L2a`.

#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub(crate) mod arena;
pub(crate) mod command;
pub(crate) mod error;
pub(crate) mod id;
pub(crate) mod lease;
pub(crate) mod policy;
#[cfg(kani)]
mod proofs;
pub(crate) mod time;
pub(crate) mod unit;

#[doc(inline)]
pub use arena::{FixedArena, SlotId};
#[doc(inline)]
pub use command::{Effect, LifecycleEvent, LifecycleState, transition};
#[doc(inline)]
pub use error::{Error, ErrorKind};
#[doc(inline)]
pub use id::{CommandId, Digest, HsmKeyId};
#[doc(inline)]
pub use lease::{DispatchPermit, WatchdogLease};
#[doc(inline)]
pub use policy::{
    ActuationPermit, Intent, RULE_MAX_STEP_MM, SINGLE_STEP_MM_MAX, check_displacement,
    evaluate_admission,
};
#[doc(inline)]
pub use time::{MonotonicNanos, MonotonicStamp, RemoteNanos, SequenceId, WallNanos};
#[doc(inline)]
pub use unit::{Millimeters, TRAVEL_MM_MAX};
