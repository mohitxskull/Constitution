//! Volatile-zeroizing secret wrapper (`L2a`) using the vetted `zeroize` crate (`[SEC-03]`).

use core::fmt;

use zeroize::Zeroize;

/// Volatile-zeroizing secret key wrapper with constant-string redacted `Debug` (`[INV-ADAPT-01]`).
pub struct SecretKey {
    bytes: [u8; 32],
}

impl SecretKey {
    /// Wrap 32 bytes of raw key material inside a volatile-zeroizing container.
    #[must_use]
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self { bytes }
    }

    /// Borrow key bytes strictly inside cryptographic verification boundaries.
    #[must_use]
    pub const fn expose_bytes(&self) -> &[u8; 32] {
        &self.bytes
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey([REDACTED])")
    }
}

impl Drop for SecretKey {
    fn drop(&mut self) {
        self.bytes.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [INV-ADAPT-01] Debug output is constant while key material stays zeroizing.
    #[test]
    fn secret_key_debug_never_exposes_bytes() {
        let key = SecretKey::new([0xAB; 32]);
        let rendered = format!("{key:?}");
        assert_eq!(rendered, "SecretKey([REDACTED])");
        assert!(!rendered.contains("171"));
    }
}
