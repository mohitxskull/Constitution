//! Reference in-memory persistence, wire framing, and actuation bus adapter (`L2a`).
//!
//! # Threat Model
//!
//! Untrusted wire frames may be truncated, oversized, carry trailing bytes, or declare mismatched
//! protocol versions. [`codec::decode_command_frame`] enforces [`codec::FRAME_BYTES_MAX`] and
//! exact length matching before constructing domain types.
//!
//! # Resource Budget
//!
//! Bounded frame buffers (`<= 64` bytes per command frame) and pre-sized driver tables.

pub mod codec;
pub mod config;
pub mod driver;
pub mod error;

#[doc(inline)]
pub use config::AdapterConfig;
#[doc(inline)]
pub use driver::MemoryDriver;
#[doc(inline)]
pub use error::{Error, ErrorKind};
