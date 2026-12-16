//! Monotonic nanosecond timestamps for deterministic windows and watchdogs.

use crate::error::{Error, ErrorKind};

/// Monotonic nanoseconds elapsed since an arbitrary boot epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct MonotonicNanos(u64);

impl MonotonicNanos {
    /// Construct a monotonic timestamp from raw nanoseconds.
    #[must_use]
    pub const fn new(raw_ns: u64) -> Self {
        Self(raw_ns)
    }

    /// Checked addition of a nanosecond duration.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::NumericOverflow`] if `self + delta_ns` overflows `u64`.
    pub const fn try_add_ns(self, delta_ns: u64) -> Result<Self, Error> {
        match self.0.checked_add(delta_ns) {
            Some(sum) => Ok(Self(sum)),
            None => Err(Error::new(ErrorKind::NumericOverflow, u64::MAX)),
        }
    }

    /// Saturating elapsed nanoseconds since `earlier`.
    #[must_use]
    pub const fn saturating_elapsed_since(self, earlier: Self) -> u64 {
        self.0.saturating_sub(earlier.0)
    }

    /// Return raw nanoseconds.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_saturates_and_raw_value_round_trips() {
        let later = MonotonicNanos::new(30);
        let earlier = MonotonicNanos::new(10);
        assert_eq!(later.saturating_elapsed_since(earlier), 20);
        assert_eq!(earlier.saturating_elapsed_since(later), 0);
        assert_eq!(later.as_u64(), 30);
    }
}
