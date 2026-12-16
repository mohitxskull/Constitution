//! Startup configuration for `demo-engine-control`.

use crate::error::{Error, ErrorKind};

/// Validated startup bounds for [`crate::Engine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineConfig {
    active_slots_max: u32,
    watchdog_lease_ns_max: u64,
}

impl EngineConfig {
    /// Validate and construct engine bounds.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::Domain`] if `active_slots_max` or `watchdog_lease_ns_max` is zero.
    pub const fn try_new(active_slots_max: u32, watchdog_lease_ns_max: u64) -> Result<Self, Error> {
        if active_slots_max == 0 || watchdog_lease_ns_max == 0 {
            return Err(Error::new(ErrorKind::Domain, 0));
        }
        Ok(Self {
            active_slots_max,
            watchdog_lease_ns_max,
        })
    }

    /// Pre-allocated arena capacity for active commands.
    #[must_use]
    pub const fn active_slots_max(self) -> u32 {
        self.active_slots_max
    }

    /// Maximum monotonic watchdog lease duration in nanoseconds.
    #[must_use]
    pub const fn watchdog_lease_ns_max(self) -> u64 {
        self.watchdog_lease_ns_max
    }
}
