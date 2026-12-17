//! Execute one parsed migration or verification request.

use std::path::Path;
use std::process::ExitCode;

use demo_adapter_sqlite::{AuditKey, AuditWitness, DatabaseKind, FlightLog, Migrator};
use demo_ports::PortErrorKind;
use rustix::process::{DumpableBehavior, Resource, Rlimit, set_dumpable_behavior, setrlimit};

use crate::cli::{Action, Database, OutputFormat, ParsedCommand};
use crate::config::MigrateConfig;
use crate::error::{Diagnostic, Error, ErrorKind};
use crate::output;

/// Run one migrator command and map outcomes to the exit-code contract.
pub fn execute(command: &ParsedCommand) -> ExitCode {
    if let Err(err) = harden_process() {
        return output::emit_error(
            command.output,
            &Diagnostic::halted(
                "SEC-08",
                "Operational",
                &format!("process hardening failed: {err}"),
                "run on Linux with permission to change process attributes",
            ),
        );
    }
    let config = match MigrateConfig::try_new(command) {
        Ok(config) => config,
        Err(err) => return report(command.output, &err),
    };
    let migrator = Migrator::new(kind(config.database()));
    match config.action() {
        Action::Upgrade { dry_run } => upgrade(&config, migrator, dry_run),
        Action::Verify { .. } => verify(&config, migrator),
    }
}

/// Disable core dumps and process tracing before any key-bearing file I/O (`[SEC-08]`).
///
/// Runs first in [`execute`] so a crash or debugger can never capture key
/// material loaded by [`MigrateConfig`].
fn harden_process() -> Result<(), rustix::io::Errno> {
    set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
    setrlimit(
        Resource::Core,
        Rlimit {
            current: Some(0),
            maximum: Some(0),
        },
    )
}

fn kind(database: Database) -> DatabaseKind {
    match database {
        Database::Intent => DatabaseKind::Intent,
        Database::Flight => DatabaseKind::Flight,
    }
}

fn upgrade(config: &MigrateConfig, migrator: Migrator, dry_run: bool) -> ExitCode {
    if dry_run {
        if config.witness_path().is_some() {
            return report(
                config.output(),
                &Error::new(
                    ErrorKind::InvalidInput,
                    "CLI-03",
                    "`--witness-path` cannot be combined with `--dry-run`",
                    "run the upgrade without `--dry-run` to authenticate and reconcile the witness",
                ),
            );
        }
        return match migrator.inspect(config.database_path()) {
            Ok(status) => {
                output::emit_upgrade(config.output(), config.database(), dry_run, status);
                ExitCode::SUCCESS
            }
            Err(err) => report_port(config.output(), &err),
        };
    }
    let status = match migrator.upgrade(config.database_path()) {
        Ok(status) => status,
        Err(err) => return report_port(config.output(), &err),
    };
    if let Some(key) = config.audit_key() {
        match config.witness_path() {
            Some(witness_path) => {
                if let Err(exit) = authenticate_with_witness(
                    config.output(),
                    config.database_path(),
                    key,
                    witness_path,
                ) {
                    return exit;
                }
            }
            None => {
                if let Err(err) = migrator.verify_with_key(config.database_path(), key) {
                    return report_auth(config.output(), &err);
                }
            }
        }
    }
    output::emit_upgrade(config.output(), config.database(), dry_run, status);
    ExitCode::SUCCESS
}

fn verify(config: &MigrateConfig, migrator: Migrator) -> ExitCode {
    let backup = config.backup_path();
    let outcome = match backup {
        Some(backup) => migrator.verify_backup(config.database_path(), backup),
        None => migrator.verify(config.database_path()),
    };
    let status = match outcome {
        Ok(status) => status,
        Err(err) => return report_port(config.output(), &err),
    };
    if let Some(key) = config.audit_key() {
        match config.witness_path() {
            Some(witness_path) => {
                if let Err(exit) = authenticate_with_witness(
                    config.output(),
                    config.database_path(),
                    key,
                    witness_path,
                ) {
                    return exit;
                }
            }
            None => {
                if let Err(err) = migrator.verify_with_key(config.database_path(), key) {
                    return report_auth(config.output(), &err);
                }
            }
        }
        if let Some(backup) = backup
            && let Err(err) = migrator.verify_with_key(backup, key)
        {
            return report_auth(config.output(), &err);
        }
    }
    output::emit_verify(config.output(), config.database(), backup.is_some(), status);
    ExitCode::SUCCESS
}

/// Authenticate a flight checkpoint chain against an external witness.
///
/// A committed checkpoint the witness never received after a crash is
/// re-anchored through the path-based [`FlightLog::reconcile`], which verifies
/// the complete audit chain before appending anything. A witness that diverges
/// from the chain is a denial, never a silent pass (`[WIRE-05]`).
fn authenticate_with_witness(
    format: OutputFormat,
    path: &Path,
    key: &AuditKey,
    witness_path: &Path,
) -> Result<(), ExitCode> {
    let mut witness =
        AuditWitness::open(witness_path).map_err(|err| witness_failure(format, &err))?;
    match FlightLog::open_with_witness(path, key, &witness) {
        Ok(_session) => Ok(()),
        Err(open_error) => match FlightLog::reconcile(path, &mut witness, key) {
            Ok(_anchored) => FlightLog::open_with_witness(path, key, &witness)
                .map(|_session| ())
                .map_err(|err| witness_failure(format, &err)),
            Err(reconcile_error) => {
                if FlightLog::open(path, key).is_ok() {
                    Err(witness_failure(format, &reconcile_error))
                } else {
                    Err(report_auth(format, &open_error))
                }
            }
        },
    }
}

/// One witness custody, divergence or anchoring failure (exit 3).
fn witness_failure(format: OutputFormat, err: &demo_ports::Error) -> ExitCode {
    output::emit_error(
        format,
        &Diagnostic::denied(
            "WIRE-05",
            "WitnessRejected",
            &format!("external witness rejected: {err}"),
            "restore the owner-only witness file that anchors this flight journal",
        ),
    )
}

fn report(format: OutputFormat, err: &Error) -> ExitCode {
    output::emit_error(format, &err.diagnostic())
}

fn report_port(format: OutputFormat, err: &demo_ports::Error) -> ExitCode {
    let kind = match err.kind() {
        PortErrorKind::Auth => ErrorKind::Auth,
        PortErrorKind::Permanent => ErrorKind::Schema,
        PortErrorKind::Ambiguous | PortErrorKind::Transient | PortErrorKind::RateLimit => {
            ErrorKind::Storage
        }
    };
    output::emit_error(
        format,
        &Diagnostic::new(
            "STOR-05",
            kind.label(),
            &err.to_string(),
            "verify the snapshot path, schema version and backup before retrying",
            kind.class(),
        ),
    )
}

/// Keyed audit-chain rejection on a structurally valid journal (`[WIRE-05]`).
///
/// The adapter reports a wrong key and a rewritten chain as the same permanent
/// error, so both are a denial (exit 3): fail closed without retrying.
fn report_auth(format: OutputFormat, err: &demo_ports::Error) -> ExitCode {
    output::emit_error(
        format,
        &Diagnostic::denied(
            "WIRE-05",
            "Auth",
            &err.to_string(),
            "confirm the audit key matches the journal and the database is intact",
        ),
    )
}
