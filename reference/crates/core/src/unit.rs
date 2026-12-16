//! Dimensional SI physical units with checked arithmetic (`[INV-CORE-01]`).

use crate::error::{Error, ErrorKind};

/// Hard physical travel limit in millimeters (`10_000 mm = 10 m`).
pub const TRAVEL_MM_MAX: u32 = 10_000;

const _: () = {
    assert!(TRAVEL_MM_MAX > 0);
};

/// Bounded linear displacement in millimeters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Millimeters(u32);

impl Millimeters {
    /// Construct a validated displacement within [`TRAVEL_MM_MAX`].
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::BoundExceeded`] if `raw_mm` exceeds [`TRAVEL_MM_MAX`].
    pub const fn try_new(raw_mm: u32) -> Result<Self, Error> {
        if raw_mm > TRAVEL_MM_MAX {
            return Err(Error::new(ErrorKind::BoundExceeded, TRAVEL_MM_MAX as u64));
        }
        Ok(Self(raw_mm))
    }

    /// Checked addition staying within [`TRAVEL_MM_MAX`].
    ///
    /// ```
    /// use demo_core::Millimeters;
    ///
    /// let a = Millimeters::try_new(100)?;
    /// let b = Millimeters::try_new(50)?;
    /// assert_eq!(a.try_add(b)?.as_u32(), 150);
    /// # Ok::<(), demo_core::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::NumericOverflow`] on `u32` overflow or [`ErrorKind::BoundExceeded`]
    /// if the sum exceeds [`TRAVEL_MM_MAX`].
    pub const fn try_add(self, delta: Self) -> Result<Self, Error> {
        let Some(sum) = self.0.checked_add(delta.0) else {
            return Err(Error::new(ErrorKind::NumericOverflow, u32::MAX as u64));
        };
        Self::try_new(sum)
    }

    /// Return the raw millimeter count.
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn millimeters_try_add_within_travel_bound_succeeds() {
        let start = Millimeters::try_new(1_000).expect("1_000 <= TRAVEL_MM_MAX");
        let step = Millimeters::try_new(500).expect("500 <= TRAVEL_MM_MAX");
        let total = start.try_add(step).expect("1_500 <= TRAVEL_MM_MAX");
        assert_eq!(total.as_u32(), 1_500);
    }

    #[test]
    fn millimeters_try_add_above_travel_bound_rejects() {
        let near_max = Millimeters::try_new(TRAVEL_MM_MAX).expect("exact limit valid");
        let step = Millimeters::try_new(1).expect("1 valid");
        let err = near_max
            .try_add(step)
            .expect_err("must reject travel overflow");
        assert_eq!(err.kind(), ErrorKind::BoundExceeded);
    }
}
