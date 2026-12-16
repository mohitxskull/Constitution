//! Bounded flight-journal location and owner-only audit key.

use std::path::{Path, PathBuf};

use demo_adapter_sqlite::AuditKey;

use crate::error::{Error, ErrorKind};

/// Validated flight journal path and loaded audit key.
#[derive(Debug)]
pub struct ReplayConfig {
    path: PathBuf,
    audit_key: AuditKey,
}

impl ReplayConfig {
    /// Bound the operator paths and load the audit key from its `0600` file.
    ///
    /// Key material itself never crosses `argv`: only the file path does
    /// (`[SEC-03]`).
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::InvalidInput`] for an empty or oversized path, or an
    /// unsafe, unreadable or wrongly sized key file.
    pub fn try_new(path: &str, audit_key_path: &str) -> Result<Self, Error> {
        if path.is_empty() || path.len() > 4_096 {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "CLI-03",
                "journal path must be 1..=4096 bytes",
                "pass a bounded filesystem path",
            ));
        }
        if audit_key_path.is_empty() || audit_key_path.len() > 4_096 {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "CLI-03",
                "audit key path must be 1..=4096 bytes",
                "pass a bounded filesystem path",
            ));
        }
        let audit_key = AuditKey::from_file(Path::new(audit_key_path)).map_err(|err| {
            Error::new(
                ErrorKind::InvalidInput,
                "SEC-03",
                format!("audit key file rejected: {err}"),
                "provide a regular 0600 file containing exactly 32 key bytes",
            )
        })?;
        Ok(Self {
            path: PathBuf::from(path),
            audit_key,
        })
    }

    /// Filesystem location of the sealed journal.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Key used to verify every audit entry MAC and the latest checkpoint.
    #[must_use]
    pub const fn audit_key(&self) -> &AuditKey {
        &self.audit_key
    }
}
