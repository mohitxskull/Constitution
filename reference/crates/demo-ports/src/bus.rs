//! Synchronous hardware/transport bus adapter contract wired at `L3`.

use demo_core::{CommandId, Millimeters};

use crate::error::Error;

/// Synchronous actuation bus contract implemented by `L2a` adapters.
pub trait ActuationBus {
    /// Transmit an authorized actuation frame on the bus.
    ///
    /// # Errors
    ///
    /// Returns a classified [`Error`] on transport failure or ambiguity.
    fn transmit(&mut self, command_id: CommandId, step_mm: Millimeters) -> Result<(), Error>;
}
