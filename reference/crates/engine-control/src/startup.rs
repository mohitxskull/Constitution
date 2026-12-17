//! Engine-internal startup POST checks and the redacted arming record ([AUTH-05]).
//!
//! The Sans-IO engine can prove only in-process invariants. The `L3` composition root must
//! complete the external checks (storage durability pragmas, schema checksums, audit-checkpoint
//! signature, disk headroom, crypto known-answer tests) before calling
//! [`crate::Engine::arm_nominal`]; this module implements the engine-internal half only.

use core::fmt;

use demo_core::{MonotonicNanos, WatchdogLease};

use crate::error::{Error, ErrorKind};
use crate::interlock::OperatingMode;

/// Redacted effective-configuration record emitted by a successful startup self-test.
///
/// # Invariants
///
/// Holds only non-secret bounds and the monotonic arming time; no secret material or key
/// reference is copied into this record ([AUTH-05]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartupReport {
    active_slots_max: u32,
    watchdog_lease_ns_max: u64,
    armed_at: MonotonicNanos,
}

impl StartupReport {
    /// Effective active-command arena capacity in slots recorded at arming.
    #[must_use]
    pub const fn active_slots_max(self) -> u32 {
        self.active_slots_max
    }

    /// Effective watchdog lease ceiling in nanoseconds recorded at arming.
    #[must_use]
    pub const fn watchdog_lease_ns_max(self) -> u64 {
        self.watchdog_lease_ns_max
    }

    /// Monotonic timestamp at which the startup self-test passed and arming began.
    #[must_use]
    pub const fn armed_at(self) -> MonotonicNanos {
        self.armed_at
    }

    pub(crate) const fn new(
        active_slots_max: u32,
        watchdog_lease_ns_max: u64,
        armed_at: MonotonicNanos,
    ) -> Self {
        Self {
            active_slots_max,
            watchdog_lease_ns_max,
            armed_at,
        }
    }
}

impl fmt::Display for StartupReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "startup report: active_slots_max={}, watchdog_lease_ns_max={}, armed_at_ns={}",
            self.active_slots_max,
            self.watchdog_lease_ns_max,
            self.armed_at.as_u64()
        )
    }
}

/// Raw inputs to the engine-internal startup self-test.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PostInputs {
    /// Current operating mode; arming requires [`OperatingMode::SafeHold`].
    pub(crate) mode: OperatingMode,
    /// Monotonic arming timestamp supplied by the caller.
    pub(crate) now: MonotonicNanos,
    /// Last observed monotonic timestamp; `now` may not regress behind it.
    pub(crate) last_time: MonotonicNanos,
    /// Configured active-command bound in slots.
    pub(crate) active_slots_max: u32,
    /// Configured watchdog lease ceiling in nanoseconds.
    pub(crate) watchdog_lease_ns_max: u64,
    /// Pre-allocated arena capacity in slots.
    pub(crate) arena_capacity_slots: u32,
    /// Pre-reserved command-index capacity in slots.
    pub(crate) index_capacity_slots: u32,
}

/// Evidence from a passing startup self-test: the redacted report and confirmed lease.
#[derive(Debug)]
pub(crate) struct PostOutcome {
    /// Redacted effective-configuration record retained for operator inspection.
    pub(crate) report: StartupReport,
    /// Initial watchdog lease confirmed over the monotonic arming timestamp.
    pub(crate) lease: WatchdogLease,
}

/// Run the engine-internal POST checks and confirm the initial watchdog lease.
///
/// # Errors
///
/// Returns [`ErrorKind::AuthorityDenied`] outside [`OperatingMode::SafeHold`] or on a
/// regressing clock, and [`ErrorKind::Domain`] for zero bounds, arena or command-index
/// capacity differing from `active_slots_max`, or an unrepresentable lease deadline.
pub(crate) fn check(inputs: PostInputs) -> Result<PostOutcome, Error> {
    if inputs.mode != OperatingMode::SafeHold {
        return Err(Error::new(ErrorKind::AuthorityDenied, inputs.now.as_u64()));
    }
    if inputs.now < inputs.last_time {
        return Err(Error::new(ErrorKind::AuthorityDenied, inputs.now.as_u64()));
    }
    if inputs.active_slots_max == 0 || inputs.watchdog_lease_ns_max == 0 {
        return Err(Error::new(ErrorKind::Domain, 0));
    }
    if inputs.arena_capacity_slots != inputs.active_slots_max
        || inputs.index_capacity_slots != inputs.active_slots_max
    {
        return Err(Error::new(
            ErrorKind::Domain,
            u64::from(inputs.active_slots_max),
        ));
    }
    let lease = WatchdogLease::confirmed(inputs.now, inputs.watchdog_lease_ns_max)?;
    Ok(PostOutcome {
        report: StartupReport::new(
            inputs.active_slots_max,
            inputs.watchdog_lease_ns_max,
            inputs.now,
        ),
        lease,
    })
}

#[cfg(test)]
mod tests {
    use demo_core::MonotonicNanos;

    use super::{PostInputs, check};
    use crate::error::ErrorKind;
    use crate::interlock::OperatingMode;

    const NOW: MonotonicNanos = MonotonicNanos::new(10);

    fn inputs() -> PostInputs {
        PostInputs {
            mode: OperatingMode::SafeHold,
            now: NOW,
            last_time: MonotonicNanos::new(9),
            active_slots_max: 2,
            watchdog_lease_ns_max: 5,
            arena_capacity_slots: 2,
            index_capacity_slots: 2,
        }
    }

    #[test]
    fn passing_post_reports_effective_configuration() {
        let outcome = check(inputs()).expect("passing POST");
        assert_eq!(outcome.report.active_slots_max(), 2);
        assert_eq!(outcome.report.watchdog_lease_ns_max(), 5);
        assert_eq!(outcome.report.armed_at(), NOW);
        assert!(outcome.lease.active(NOW));
    }

    #[test]
    fn every_failed_check_is_rejected_with_its_own_fault() {
        let cases = [
            (
                PostInputs {
                    mode: OperatingMode::Nominal,
                    ..inputs()
                },
                ErrorKind::AuthorityDenied,
            ),
            (
                PostInputs {
                    now: MonotonicNanos::new(8),
                    ..inputs()
                },
                ErrorKind::AuthorityDenied,
            ),
            (
                PostInputs {
                    active_slots_max: 0,
                    ..inputs()
                },
                ErrorKind::Domain,
            ),
            (
                PostInputs {
                    watchdog_lease_ns_max: 0,
                    ..inputs()
                },
                ErrorKind::Domain,
            ),
            (
                PostInputs {
                    index_capacity_slots: 3,
                    ..inputs()
                },
                ErrorKind::Domain,
            ),
            (
                PostInputs {
                    arena_capacity_slots: 3,
                    ..inputs()
                },
                ErrorKind::Domain,
            ),
            (
                PostInputs {
                    index_capacity_slots: 1,
                    ..inputs()
                },
                ErrorKind::Domain,
            ),
            (
                PostInputs {
                    now: MonotonicNanos::new(u64::MAX),
                    watchdog_lease_ns_max: 1,
                    ..inputs()
                },
                ErrorKind::Domain,
            ),
        ];
        for (input, expected) in cases {
            let err = check(input).expect_err("failed POST must be rejected");
            assert_eq!(err.kind(), expected);
        }
    }
}
