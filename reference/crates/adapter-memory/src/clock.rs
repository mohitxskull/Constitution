//! Process-local monotonic time for the single-process demonstration.

use demo_core::MonotonicNanos;
use std::time::Instant;

/// Shared origin for grant, receipt, dispatch and adapter timestamps.
#[derive(Debug)]
pub struct SessionClock(Instant);

impl SessionClock {
    /// Sample the process clock once at the adapter boundary.
    #[must_use]
    #[expect(
        clippy::disallowed_methods,
        reason = "NUM-05 sole session clock origin in L2a"
    )]
    pub fn start() -> Self {
        Self(Instant::now())
    }

    /// An unrepresentable elapsed time expires every finite lease.
    #[must_use]
    pub fn sample(&self) -> MonotonicNanos {
        MonotonicNanos::new(u64::try_from(self.0.elapsed().as_nanos()).unwrap_or(u64::MAX))
    }
}
