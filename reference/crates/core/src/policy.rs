//! Pure deny-by-default actuation admission policy (`[INV-CORE-02]`).

use crate::error::{Error, ErrorKind};
use crate::id::{CommandId, Digest};
use crate::unit::Millimeters;

/// Exact fields shared by the admission decision and durable receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Intent {
    /// Idempotency key.
    pub command_id: CommandId,
    /// Validated requested displacement.
    pub step_mm: Millimeters,
    /// Canonical digest supplied by the caller.
    pub command_hash: Digest,
}

/// Single-use proof that [`crate::policy::evaluate_admission`] approved one actuation.
#[derive(Debug)]
#[must_use = "unused capability permit drops authority without executing"]
pub struct ActuationPermit {
    intent: Intent,
}

impl ActuationPermit {
    /// Only the policy can mint authority after validation.
    const fn mint_internal(intent: Intent) -> Self {
        Self { intent }
    }

    /// Consume the permit by value and return its exact approved intent.
    #[must_use]
    pub const fn consume(self) -> Intent {
        self.intent
    }
}

/// Rule ID recorded when displacement exceeds single-step safety limit.
pub const RULE_MAX_STEP_MM: u64 = 101;
/// Maximum allowed single actuation step in millimeters.
pub const SINGLE_STEP_MM_MAX: u32 = 250;

/// Evaluate pure safety policy and mint a single-use [`ActuationPermit`] on approval.
///
/// # Errors
///
/// Returns [`ErrorKind::PolicyDenied`] if `step_mm` exceeds [`SINGLE_STEP_MM_MAX`].
pub const fn evaluate_admission(intent: Intent) -> Result<ActuationPermit, Error> {
    match check_displacement(intent.step_mm) {
        Ok(()) => Ok(ActuationPermit::mint_internal(intent)),
        Err(err) => Err(err),
    }
}

/// Check the same displacement bound for previews and admission without granting authority.
///
/// # Errors
///
/// Returns [`ErrorKind::PolicyDenied`] above the inclusive single-step limit.
pub const fn check_displacement(step_mm: Millimeters) -> Result<(), Error> {
    if step_mm.as_u32() > SINGLE_STEP_MM_MAX {
        return Err(Error::new(ErrorKind::PolicyDenied, RULE_MAX_STEP_MM));
    }
    Ok(())
}
