//! Bounded flight-journal location, optional external witness and owner-only audit key path.

use std::path::{Path, PathBuf};

use demo_adapter_sqlite::AuditKey;

use crate::error::{Error, ErrorKind};

/// Maximum accepted path length.
const PATH_BYTES_MAX: usize = 4_096;

/// Validated flight journal path, optional witness path and the key path loaded by the run path.
///
/// Parsing never touches the filesystem: the witness and key files are opened only
/// by the run path after the process has hardened itself (`[SEC-03]`, `[SEC-08]`).
#[derive(Debug)]
pub struct ReplayConfig {
    path: PathBuf,
    audit_key_path: PathBuf,
    witness_path: Option<PathBuf>,
}

impl ReplayConfig {
    /// Bound the operator paths without opening any file.
    ///
    /// Key material itself never crosses `argv`: only the file path does
    /// (`[SEC-03]`). The witness path is optional; when present it must be
    /// bounded like the other paths.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::InvalidInput`] for an empty or oversized path.
    pub fn try_new(
        path: &str,
        audit_key_path: &str,
        witness_path: Option<&str>,
    ) -> Result<Self, Error> {
        if path.is_empty() || path.len() > PATH_BYTES_MAX {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "CLI-03",
                "journal path must be 1..=4096 bytes",
                "pass a bounded filesystem path",
            ));
        }
        if audit_key_path.is_empty() || audit_key_path.len() > PATH_BYTES_MAX {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "CLI-03",
                "audit key path must be 1..=4096 bytes",
                "pass a bounded filesystem path",
            ));
        }
        let witness_path = match witness_path {
            Some(witness) if witness.is_empty() || witness.len() > PATH_BYTES_MAX => {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    "CLI-03",
                    "witness path must be 1..=4096 bytes",
                    "pass a bounded filesystem path or omit `--witness-path`",
                ));
            }
            Some(witness) => Some(PathBuf::from(witness)),
            None => None,
        };
        Ok(Self {
            path: PathBuf::from(path),
            audit_key_path: PathBuf::from(audit_key_path),
            witness_path,
        })
    }

    /// Filesystem location of the sealed journal.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Optional external checkpoint witness the journal must match.
    #[must_use]
    pub fn witness_path(&self) -> Option<&Path> {
        self.witness_path.as_deref()
    }

    /// Load the audit key from its `0600` file.
    ///
    /// Called by the run path after process hardening, never during parsing.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::Auth`] if the key file is unsafe, unreadable
    /// or not exactly 32 bytes: custody rejection is an auth denial (`[CLI-05]`).
    pub fn load_audit_key(&self) -> Result<AuditKey, Error> {
        AuditKey::from_file(&self.audit_key_path).map_err(|err| {
            Error::new(
                ErrorKind::Auth,
                "SEC-03",
                format!("audit key file rejected: {err}"),
                "provide a regular 0600 file containing exactly 32 key bytes",
            )
        })
    }
}
