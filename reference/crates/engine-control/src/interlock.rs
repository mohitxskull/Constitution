//! Fault-containment operating modes and safety interlock evaluation (`[INV-ENG-02]`).

/// Graded operating modes isolating non-essential faults from primary control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperatingMode {
    /// Full actuation capability active.
    Nominal,
    /// Non-essential load shed; new risk blocked while stabilizing active commands.
    Degraded,
    /// Controlled hold state awaiting operator/reconciler clearance.
    SafeHold,
    /// Immediate emergency halt; zero actuations permitted.
    EmergencyHalt,
}

impl OperatingMode {
    /// Return whether new actuations may be admitted in this mode.
    #[must_use]
    pub const fn permits_actuation(self) -> bool {
        matches!(self, Self::Nominal)
    }

    /// Return whether watchdog renewals should continue in this mode.
    #[must_use]
    pub const fn permits_watchdog_renewal(self) -> bool {
        !matches!(self, Self::EmergencyHalt)
    }
}
