//! Validated startup configuration for `demo-migrate`.

use std::path::{Path, PathBuf};

use demo_adapter_sqlite::AuditKey;

use crate::cli::{Action, Database, OutputFormat, ParsedCommand};
use crate::error::{Error, ErrorKind};

/// Maximum accepted path length.
const PATH_BYTES_MAX: usize = 4_096;

/// Validated migrator invocation with paths and key custody resolved once.
#[derive(Debug)]
pub struct MigrateConfig {
    database: Database,
    action: Action,
    database_path: PathBuf,
    backup_path: Option<PathBuf>,
    output: OutputFormat,
}

impl MigrateConfig {
    /// Validate paths and flight audit-key custody once at startup.
    ///
    /// The key file is opened through the adapter's owner-only loader; key
    /// material never crosses `argv` or the environment (`[SEC-03]`).
    ///
    /// # Errors
    ///
    /// Rejects empty or oversized paths and a missing or unsafe audit key file.
    pub fn try_new(command: &ParsedCommand) -> Result<Self, Error> {
        let database_path = bounded_path(&command.database_path, "database")?;
        let backup_path = command
            .backup_path
            .as_deref()
            .map(|path| bounded_path(path, "backup"))
            .transpose()?;
        if command.database == Database::Flight {
            check_audit_key(command.audit_key_file.as_deref())?;
        }
        Ok(Self {
            database: command.database,
            action: command.action,
            database_path,
            backup_path,
            output: command.output,
        })
    }

    /// Database family selected by the noun.
    #[must_use]
    pub const fn database(&self) -> Database {
        self.database
    }

    /// Action selected by the verb.
    #[must_use]
    pub const fn action(&self) -> Action {
        self.action
    }

    /// Live database path.
    #[must_use]
    pub fn database_path(&self) -> &Path {
        &self.database_path
    }

    /// Optional backup path for verification.
    #[must_use]
    pub fn backup_path(&self) -> Option<&Path> {
        self.backup_path.as_deref()
    }

    /// Output encoding.
    #[must_use]
    pub const fn output(&self) -> OutputFormat {
        self.output
    }
}

fn check_audit_key(path: Option<&str>) -> Result<(), Error> {
    let path = path.ok_or_else(|| {
        Error::new(
            ErrorKind::Auth,
            "SEC-03",
            "missing `--audit-key-file`",
            "supply an owner-only 32-byte audit key file",
        )
    })?;
    let key = AuditKey::from_file(Path::new(path)).map_err(|err| {
        Error::new(
            ErrorKind::Auth,
            "SEC-03",
            format!("audit key file rejected: {err}"),
            "provide a regular 0600 file containing exactly 32 key bytes",
        )
    })?;
    drop(key);
    Ok(())
}

fn bounded_path(raw: &str, label: &str) -> Result<PathBuf, Error> {
    if raw.is_empty() || raw.len() > PATH_BYTES_MAX {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-03",
            format!("{label} path must be 1..={PATH_BYTES_MAX} bytes"),
            "pass a bounded filesystem path",
        ));
    }
    Ok(PathBuf::from(raw))
}
