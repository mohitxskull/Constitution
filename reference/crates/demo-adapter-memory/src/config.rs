//! Validated startup configuration for `demo-adapter-memory`.

use crate::error::{Error, ErrorKind};

/// Bounded capacities for [`crate::MemoryDriver`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdapterConfig {
    records_max: usize,
}

impl AdapterConfig {
    /// Construct validated adapter bounds.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::CapacityExceeded`] if `records_max` is zero.
    pub const fn try_new(records_max: usize) -> Result<Self, Error> {
        if records_max == 0 {
            return Err(Error::new(ErrorKind::CapacityExceeded, 0));
        }
        Ok(Self { records_max })
    }

    /// Maximum stored intent records.
    #[must_use]
    pub const fn records_max(self) -> usize {
        self.records_max
    }
}
