//! Clock-domain separation and same-tick ordering for deterministic windows and watchdogs.
//!
//! # Clock Domains
//!
//! [`MonotonicNanos`] is a local monotonic origin: its epoch is arbitrary and it is comparable
//! only within one host boot. [`WallNanos`] is UTC epoch time from the wall clock, and
//! [`RemoteNanos`] is a timestamp produced by another host. There is no `From`/`Into` conversion
//! and no cross-domain `PartialEq`/`PartialOrd` between them, so comparing a remote timestamp
//! with a local lease deadline is a compile error (`[NUM-07]`, `[INV-CORE-06]`).
//!
//! A host suspend or VM pause freezes bare `CLOCK_MONOTONIC`; where suspend is in the threat
//! model, watchdog and lease expiry must use `CLOCK_BOOTTIME` or a tested suspend-fault detector.
//! Remote and wall timestamps never order local lease events. Same-tick events order by
//! [`MonotonicStamp`] over `(MonotonicNanos, SequenceId)` because a bare timestamp is never a
//! unique key.

use core::cmp::Ordering;

use crate::error::{Error, ErrorKind};

/// Nanoseconds in one second for epoch/parts conversions.
const NANOS_PER_SECOND: u64 = 1_000_000_000;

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

/// UTC epoch nanoseconds from the wall-clock domain.
///
/// Deliberately not comparable or convertible with [`MonotonicNanos`] (`[NUM-07]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct WallNanos(u64);

// Keep in sync with RemoteNanos.
impl WallNanos {
    /// Construct from raw nanoseconds in the wall domain.
    #[must_use]
    pub const fn from_nanos(raw_ns: u64) -> Self {
        Self(raw_ns)
    }

    /// Construct from Unix-epoch seconds and subsecond nanoseconds.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::BoundExceeded`] if `subsec_nanos >= NANOS_PER_SECOND` and
    /// [`ErrorKind::NumericOverflow`] if the total does not fit in `u64` nanoseconds.
    pub fn try_new(seconds: u64, subsec_nanos: u32) -> Result<Self, Error> {
        match epoch_nanos(seconds, subsec_nanos) {
            Ok(total) => Ok(Self(total)),
            Err(err) => Err(err),
        }
    }

    /// Return total nanoseconds since the Unix epoch.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

/// Nanosecond timestamp produced by another host's clock.
///
/// Deliberately not comparable or convertible with [`MonotonicNanos`] or [`WallNanos`]
/// (`[NUM-07]`); it never orders local lease events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct RemoteNanos(u64);

// Keep in sync with WallNanos.
impl RemoteNanos {
    /// Construct from raw nanoseconds in the remote domain.
    #[must_use]
    pub const fn from_nanos(raw_ns: u64) -> Self {
        Self(raw_ns)
    }

    /// Construct from epoch seconds and subsecond nanoseconds.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::BoundExceeded`] if `subsec_nanos >= NANOS_PER_SECOND` and
    /// [`ErrorKind::NumericOverflow`] if the total does not fit in `u64` nanoseconds.
    pub fn try_new(seconds: u64, subsec_nanos: u32) -> Result<Self, Error> {
        match epoch_nanos(seconds, subsec_nanos) {
            Ok(total) => Ok(Self(total)),
            Err(err) => Err(err),
        }
    }

    /// Return total nanoseconds carried by this remote timestamp.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

/// Non-zero sequence number breaking ties between events sharing one timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SequenceId(u64);

impl SequenceId {
    /// Parse a non-zero sequence identifier.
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

    /// Return the underlying sequence value.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    /// Next sequence value, or an overflow error at `u64::MAX` instead of wrapping to zero.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::NumericOverflow`] when this sequence is exhausted.
    pub const fn checked_successor(self) -> Result<Self, Error> {
        match self.0.checked_add(1) {
            Some(next) => Ok(Self(next)),
            None => Err(Error::new(ErrorKind::NumericOverflow, u64::MAX)),
        }
    }
}

/// Total order over same-origin events: timestamp first, sequence breaks ties.
///
/// Ordered lexicographically by `(nanos, sequence)`: a later nanosecond always dominates, and
/// equal nanoseconds order by [`SequenceId`] (`[NUM-07]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MonotonicStamp {
    nanos: MonotonicNanos,
    sequence: SequenceId,
}

impl MonotonicStamp {
    /// Pair one monotonic timestamp with its same-tick sequence number.
    #[must_use]
    pub const fn new(nanos: MonotonicNanos, sequence: SequenceId) -> Self {
        Self { nanos, sequence }
    }

    /// Timestamp component.
    #[must_use]
    pub const fn nanos(self) -> MonotonicNanos {
        self.nanos
    }

    /// Tie-breaking sequence component.
    #[must_use]
    pub const fn sequence(self) -> SequenceId {
        self.sequence
    }
}

impl Ord for MonotonicStamp {
    fn cmp(&self, other: &Self) -> Ordering {
        self.nanos
            .cmp(&other.nanos)
            .then(self.sequence.cmp(&other.sequence))
    }
}

impl PartialOrd for MonotonicStamp {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Combine epoch seconds and subsecond nanoseconds with explicit bounds checks.
fn epoch_nanos(seconds: u64, subsec_nanos: u32) -> Result<u64, Error> {
    let subsec = u64::from(subsec_nanos);
    if subsec >= NANOS_PER_SECOND {
        return Err(Error::new(ErrorKind::BoundExceeded, subsec));
    }
    match seconds.checked_mul(NANOS_PER_SECOND) {
        Some(epoch_ns) => match epoch_ns.checked_add(subsec) {
            Some(total) => Ok(total),
            None => Err(Error::new(ErrorKind::NumericOverflow, u64::MAX)),
        },
        None => Err(Error::new(ErrorKind::NumericOverflow, u64::MAX)),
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

    /// [INV-CORE-06] Wall and remote constructors reject bad subseconds and overflow.
    #[test]
    fn wall_and_remote_parts_are_checked() {
        for subsec in [u32::try_from(NANOS_PER_SECOND).expect("fits u32"), u32::MAX] {
            assert_eq!(
                WallNanos::try_new(0, subsec).map_err(|err| err.kind()),
                Err(ErrorKind::BoundExceeded)
            );
            assert_eq!(
                RemoteNanos::try_new(0, subsec).map_err(|err| err.kind()),
                Err(ErrorKind::BoundExceeded)
            );
        }
        assert_eq!(
            WallNanos::try_new(u64::MAX, 0).map_err(|err| err.kind()),
            Err(ErrorKind::NumericOverflow)
        );
        assert_eq!(
            RemoteNanos::try_new(u64::MAX, 0).map_err(|err| err.kind()),
            Err(ErrorKind::NumericOverflow)
        );
        assert_eq!(
            WallNanos::try_new(2, 3).expect("valid wall").as_u64(),
            2_000_000_003
        );
        assert_eq!(
            RemoteNanos::try_new(2, 3).expect("valid remote").as_u64(),
            2_000_000_003
        );
        assert_eq!(WallNanos::from_nanos(7).as_u64(), 7);
        assert_eq!(RemoteNanos::from_nanos(7).as_u64(), 7);
    }

    /// [INV-CORE-06] Sequences are non-zero and stop at exhaustion instead of wrapping.
    #[test]
    fn sequence_rejects_zero_and_successor_stops_at_max() {
        assert_eq!(
            SequenceId::try_new(0).map_err(|err| err.kind()),
            Err(ErrorKind::BoundExceeded)
        );
        let first = SequenceId::try_new(1).expect("first sequence");
        assert_eq!(first.checked_successor().expect("successor").as_u64(), 2);
        let last = SequenceId::try_new(u64::MAX).expect("maximum sequence");
        assert_eq!(
            last.checked_successor().map_err(|err| err.kind()),
            Err(ErrorKind::NumericOverflow)
        );
    }

    /// [INV-CORE-06] Same-nanosecond ties break by sequence; different nanos dominate it.
    #[test]
    fn stamp_orders_nanos_then_sequence() {
        let early = MonotonicStamp::new(
            MonotonicNanos::new(5),
            SequenceId::try_new(9).expect("sequence"),
        );
        let late_sequence = MonotonicStamp::new(
            MonotonicNanos::new(5),
            SequenceId::try_new(10).expect("sequence"),
        );
        let later_nanos = MonotonicStamp::new(
            MonotonicNanos::new(6),
            SequenceId::try_new(1).expect("sequence"),
        );
        assert!(early < late_sequence, "same tick orders by sequence");
        assert!(
            late_sequence < later_nanos,
            "later nanos dominate a higher sequence"
        );
        assert_eq!(early.nanos(), MonotonicNanos::new(5));
        assert_eq!(early.sequence().as_u64(), 9);
    }
}
