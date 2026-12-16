//! Injected deterministic/CSPRNG entropy capability port (`L1`).

/// Cryptographic or seeded-simulation entropy source for nonces and IDs.
pub trait Entropy {
    /// Fill `target` with uniform random bytes.
    fn fill_bytes(&mut self, target: &mut [u8]);
}
