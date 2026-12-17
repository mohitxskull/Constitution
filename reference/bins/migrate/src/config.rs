//! Validated startup configuration for `demo-migrate`.

use std::path::{Path, PathBuf};

use demo_adapter_sqlite::{AuditKey, AuditWitness};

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
    witness_path: Option<PathBuf>,
    audit_key: Option<AuditKey>,
    output: OutputFormat,
}

impl MigrateConfig {
    /// Validate paths, witness custody and flight audit-key custody once at startup.
    ///
    /// The witness (when supplied) is validated before the key file is opened, so
    /// an unsafe witness can never be paired with key-bearing I/O (`[WIRE-05]`,
    /// `[SEC-03]`). The key file is opened through the adapter's owner-only
    /// loader; key material never crosses `argv` or the environment. The key is
    /// retained so the migration path can authenticate the audit chain instead
    /// of discarding it after a custody-only check.
    ///
    /// # Errors
    ///
    /// Rejects empty or oversized paths, an unsafe or missing witness, and a
    /// missing or unsafe audit key file.
    pub fn try_new(command: &ParsedCommand) -> Result<Self, Error> {
        let database_path = bounded_path(&command.database_path, "database")?;
        let backup_path = command
            .backup_path
            .as_deref()
            .map(|path| bounded_path(path, "backup"))
            .transpose()?;
        let witness_path = command
            .witness_path
            .as_deref()
            .map(|path| bounded_path(path, "witness"))
            .transpose()?;
        if let Some(path) = witness_path.as_deref() {
            precheck_witness(path)?;
        }
        let audit_key = match command.database {
            Database::Flight => Some(load_audit_key(command.audit_key_file.as_deref())?),
            Database::Intent => None,
        };
        Ok(Self {
            database: command.database,
            action: command.action,
            database_path,
            backup_path,
            witness_path,
            audit_key,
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

    /// Optional external witness that must match the flight checkpoint chain.
    #[must_use]
    pub fn witness_path(&self) -> Option<&Path> {
        self.witness_path.as_deref()
    }

    /// Audit key for flight journals; never present for the intent journal.
    #[must_use]
    pub fn audit_key(&self) -> Option<&AuditKey> {
        self.audit_key.as_ref()
    }

    /// Output encoding.
    #[must_use]
    pub const fn output(&self) -> OutputFormat {
        self.output
    }
}

/// Validate an existing witness before the audit key is opened (`[WIRE-05]`, `[SEC-03]`).
///
/// Verification and upgrade never create a witness: a missing, unsafe or
/// malformed file is a denial, not a fresh start. Each later operation
/// revalidates custody on its own descriptor, so this early check cannot be
/// raced into trusting a swapped path.
fn precheck_witness(path: &Path) -> Result<(), Error> {
    let witness = AuditWitness::open(path).map_err(|err| witness_error(&err))?;
    witness
        .latest()
        .map(|_record| ())
        .map_err(|err| witness_error(&err))
}

/// Map one witness custody or record-format failure to an auth denial.
fn witness_error(err: &demo_ports::Error) -> Error {
    Error::new(
        ErrorKind::Auth,
        "WIRE-05",
        format!("external witness rejected: {err}"),
        "provide the owner-only witness file that anchors this flight journal",
    )
}

fn load_audit_key(path: Option<&str>) -> Result<AuditKey, Error> {
    let path = path.ok_or_else(|| {
        Error::new(
            ErrorKind::Auth,
            "SEC-03",
            "missing `--audit-key-file`",
            "supply an owner-only 32-byte audit key file",
        )
    })?;
    AuditKey::from_file(Path::new(path)).map_err(|err| {
        Error::new(
            ErrorKind::Auth,
            "SEC-03",
            format!("audit key file rejected: {err}"),
            "provide a regular 0600 file containing exactly 32 key bytes",
        )
    })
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
