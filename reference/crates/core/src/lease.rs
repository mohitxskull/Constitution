//! [INV-CORE-05] A handoff borrows one confirmed lease until the sink consumes it.

use crate::{ActuationPermit, Error, ErrorKind, Intent, MonotonicNanos};

/// Monotonic interval supplied by the trusted supervisor boundary.
#[derive(Debug)]
pub struct WatchdogLease {
    start: MonotonicNanos,
    end: MonotonicNanos,
}

/// A non-copyable handoff. A bare admission decision cannot be sent to the bus.
#[must_use]
#[derive(Debug)]
pub struct DispatchPermit<'lease> {
    lease: &'lease WatchdogLease,
    claimed_at: MonotonicNanos,
    admission: ActuationPermit,
}

impl WatchdogLease {
    /// Record a confirmed grant. The end of the interval is exclusive.
    ///
    /// # Errors
    ///
    /// Rejects zero duration or an unrepresentable deadline.
    pub fn confirmed(start: MonotonicNanos, duration_ns: u64) -> Result<Self, Error> {
        if duration_ns == 0 {
            return Err(Error::new(ErrorKind::BoundExceeded, duration_ns));
        }
        Ok(Self {
            start,
            end: start.try_add_ns(duration_ns)?,
        })
    }

    /// Check the half-open grant interval.
    #[must_use]
    pub fn active(&self, now: MonotonicNanos) -> bool {
        self.start <= now && now < self.end
    }

    /// Start of the half-open grant interval.
    #[must_use]
    pub const fn start(&self) -> MonotonicNanos {
        self.start
    }

    /// Exclusive end of the grant interval.
    #[must_use]
    pub const fn end(&self) -> MonotonicNanos {
        self.end
    }

    /// Transfer the stored approval only after the time check succeeds.
    ///
    /// # Errors
    ///
    /// Rejects stale time or a missing approval without modifying the pending slot.
    pub fn claim(
        &self,
        now: MonotonicNanos,
        pending: &mut Option<ActuationPermit>,
    ) -> Result<DispatchPermit<'_>, Error> {
        if !self.active(now) {
            return Err(Error::new(ErrorKind::PolicyDenied, now.as_u64()));
        }
        let admission = pending
            .take()
            .ok_or_else(|| Error::new(ErrorKind::IllegalTransition, 1))?;
        Ok(DispatchPermit {
            lease: self,
            claimed_at: now,
            admission,
        })
    }
}

impl DispatchPermit<'_> {
    /// Consume the approval at the sink using a fresh sample of the same clock.
    ///
    /// # Errors
    ///
    /// A regressing clock or expired lease invalidates the handoff.
    pub fn consume(self, now: MonotonicNanos) -> Result<Intent, Error> {
        if now < self.claimed_at || !self.lease.active(now) {
            return Err(Error::new(ErrorKind::PolicyDenied, now.as_u64()));
        }
        Ok(self.admission.consume())
    }
}
