//! Pure deny-by-default actuation admission policy (`[INV-CORE-02]`).

use crate::command::ActuationPermit;
use crate::error::{Error, ErrorKind};
use crate::id::Digest;
use crate::unit::Millimeters;

/// Rule ID recorded when displacement exceeds single-step safety limit.
pub const RULE_MAX_STEP_MM: u64 = 101;
/// Maximum allowed single actuation step in millimeters.
pub const SINGLE_STEP_MM_MAX: u32 = 250;

/// Evaluate pure safety policy and mint a single-use [`ActuationPermit`] on approval.
///
/// # Errors
///
/// Returns [`ErrorKind::PolicyDenied`] if `step_mm` exceeds [`SINGLE_STEP_MM_MAX`].
pub const fn evaluate_admission(
    step_mm: Millimeters,
    command_hash: Digest,
) -> Result<ActuationPermit, Error> {
    if step_mm.as_u32() > SINGLE_STEP_MM_MAX {
        return Err(Error::new(ErrorKind::PolicyDenied, RULE_MAX_STEP_MM));
    }
    Ok(ActuationPermit::mint_internal(command_hash))
}
