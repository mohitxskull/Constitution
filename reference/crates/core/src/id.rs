//! Strongly typed domain identifiers and cryptographic digests.

use crate::error::{Error, ErrorKind};

/// Non-zero idempotent command identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommandId(u64);

/// Fixed 32-byte domain-separated SHA-256 digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Digest([u8; 32]);

/// Opaque non-zero HSM key handle (`L0` never holds raw secret bytes, `[SEC-03]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HsmKeyId(u32);

impl CommandId {
    /// Parse a non-zero command identifier.
    ///
    /// ```
    /// use demo_core::{CommandId, ErrorKind};
    ///
    /// assert_eq!(CommandId::try_new(42)?.as_u64(), 42);
    /// assert_eq!(CommandId::try_new(0).unwrap_err().kind(), ErrorKind::BoundExceeded);
    /// # Ok::<(), demo_core::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::BoundExceeded`] if `raw` is zero.
    pub const fn try_new(raw: u64) -> Result<Self, Error> {
        if raw == 0 {
            return Err(Error::new(ErrorKind::BoundExceeded, 0));
        }
        Ok(Self(raw))
    }

    /// Return the underlying fixed-width identifier.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

impl Digest {
    /// Construct a digest from 32 canonical bytes.
    #[must_use]
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Borrow the underlying 32-byte slice.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl HsmKeyId {
    /// Parse a non-zero HSM key identifier.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::BoundExceeded`] if `raw` is zero.
    pub const fn try_new(raw: u32) -> Result<Self, Error> {
        if raw == 0 {
            return Err(Error::new(ErrorKind::BoundExceeded, 0));
        }
        Ok(Self(raw))
    }

    /// Return the underlying fixed-width key handle.
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [INV-CORE-03] Key handles stay opaque, non-zero and never carry raw secret bytes.
    #[test]
    fn hsm_key_handle_rejects_zero_and_round_trips() {
        assert_eq!(
            HsmKeyId::try_new(0).map_err(|err| err.kind()),
            Err(ErrorKind::BoundExceeded)
        );
        let handle = HsmKeyId::try_new(7).expect("nonzero handle");
        assert_eq!(handle.as_u32(), 7);
    }
}
