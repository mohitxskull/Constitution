//! Synchronous storage adapter contract wired at the `L3` composition root.

use demo_core::Intent;

use crate::error::Error;

/// Synchronous persistence driver contract for durable intents.
pub trait IntentStore {
    /// Durably persist an intent record prior to external actuation.
    ///
    /// # Errors
    ///
    /// Returns a classified [`Error`] if durable storage fails.
    fn persist_intent(&mut self, intent: Intent) -> Result<(), Error>;
}
