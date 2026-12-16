//! Startup configuration for `demo-ctl`.

use demo_adapter_memory::AdapterConfig;
use demo_engine_control::EngineConfig;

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
    /// Returns a diagnostic string if any static bound fails validation.
    pub fn default_bounded() -> Result<Self, String> {
        let engine = EngineConfig::try_new(64, 1_000_000).map_err(|err| err.to_string())?;
        let adapter = AdapterConfig::try_new(64).map_err(|err| err.to_string())?;
        Ok(Self { engine, adapter })
    }
}
