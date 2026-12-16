//! Reference in-memory persistence, wire framing, volatile secrets, and actuation bus adapter (`L2a`).
//!
//! # Invariants
//!
//! - `[INV-ADAPT-01]`: [`SecretKey`] wipes key material via volatile `zeroize` on drop and redacts `Debug`.
//!
//! # Threat Model
//!
//! Untrusted wire frames may be truncated, oversized, carry trailing bytes, or declare mismatched
//! protocol versions. [`decode_command_frame`] enforces [`FRAME_BYTES_MAX`] and exact length
//! matching before constructing domain types.
//!
//! # Resource Budget
//!
//! Bounded frame buffers (`<= 64` bytes per command frame) and pre-sized driver tables.
//!
//! # Design Decisions
//!
//! - Volatile secret zeroization lives in `L2a` via the vetted `zeroize` crate (`default-features = false`)
//!   rather than a hand-rolled `Drop` loop in `L0`, preventing LLVM dead-store elimination in release builds.

pub(crate) mod clock;
pub(crate) mod codec;
pub(crate) mod config;
pub(crate) mod driver;
pub(crate) mod error;
pub(crate) mod secret;

#[doc(inline)]
pub use clock::SessionClock;
#[doc(inline)]
pub use codec::{
    COMMAND_FRAME_BYTES, FRAME_BYTES_MAX, PROTOCOL_VERSION, decode_command_frame,
    encode_command_frame,
};
#[doc(inline)]
pub use config::AdapterConfig;
#[doc(inline)]
pub use driver::MemoryDriver;
#[doc(inline)]
pub use error::{Error, ErrorKind};
#[doc(inline)]
pub use secret::SecretKey;
