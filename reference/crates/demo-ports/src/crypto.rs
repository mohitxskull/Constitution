//! Horizontal synchronous cryptographic verification capability port (`L1`).

use demo_core::Digest;

/// Pure horizontal digest verification contract.
pub trait SignatureVerifier {
    /// Verify a message digest against an expected detached tag.
    fn verify_tag(&self, digest: Digest, tag: &[u8; 32]) -> bool;
}
