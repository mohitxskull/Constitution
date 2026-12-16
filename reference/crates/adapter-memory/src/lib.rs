//! Reference in-memory persistence, wire framing, and actuation bus adapter (`L2a`).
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

pub(crate) mod codec;
pub(crate) mod config;
pub(crate) mod driver;
pub(crate) mod error;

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
