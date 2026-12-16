//! Startup configuration for `demo-ctl`.

use demo_adapter_memory::AdapterConfig;
use demo_engine_control::EngineConfig;

use crate::error::{Error, ErrorKind};

/// Validated runtime configuration assembled once at startup.
#[derive(Debug, Clone, Copy)]
pub struct RuntimeConfig {
    /// Engine slot and watchdog bounds.
    pub engine: EngineConfig,
    /// Adapter storage bounds.
    pub adapter: AdapterConfig,
}

impl RuntimeConfig {
    /// Build default bounded runtime limits.
    ///
    /// # Errors
    ///
    /// Returns a typed [`Error`] if any static bound fails validation.
    pub fn default_bounded() -> Result<Self, Error> {
        let engine = EngineConfig::try_new(64, 1_000_000_000).map_err(|err| {
            Error::new(
                ErrorKind::InvalidInput,
                "CONFIG",
                err.to_string(),
                "adjust engine startup bounds",
            )
        })?;
        let adapter = AdapterConfig::try_new(64).map_err(|err| {
            Error::new(
                ErrorKind::InvalidInput,
                "CONFIG",
                err.to_string(),
                "adjust adapter startup bounds",
            )
        })?;
        Ok(Self { engine, adapter })
    }
}
