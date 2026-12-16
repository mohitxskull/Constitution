//! Startup configuration for `demo-ctl`.

use std::path::Path;

use demo_adapter_memory::AdapterConfig;
use demo_adapter_sqlite::AuditKey;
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

    /// Load the flight audit key once from its owner-only file.
    ///
    /// Key material is never accepted from `argv` or the environment: only the file
    /// path crosses the CLI boundary ([SEC-03], [SEC-05]).
    ///
    /// # Errors
    ///
    /// Returns an auth [`Error`] if the file is unsafe, unreadable or not 32 bytes.
    pub fn audit_key(path: Option<&str>) -> Result<Option<AuditKey>, Error> {
        path.map(|path| {
            AuditKey::from_file(Path::new(path)).map_err(|err| {
                Error::new(
                    ErrorKind::Auth,
                    "SEC-03",
                    format!("audit key file rejected: {err}"),
                    "provide a regular 0600 file containing exactly 32 key bytes",
                )
            })
        })
        .transpose()
    }
}
