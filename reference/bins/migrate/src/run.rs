//! Execute one parsed migration or verification request.

use std::process::ExitCode;

use demo_adapter_sqlite::{DatabaseKind, Migrator};
use demo_ports::PortErrorKind;

use crate::cli::{Action, Database, OutputFormat, ParsedCommand};
use crate::config::MigrateConfig;
use crate::error::{Error, ErrorKind};
use crate::output;

/// Run one migrator command and map outcomes to the exit-code contract.
pub fn execute(command: &ParsedCommand) -> ExitCode {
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

fn kind(database: Database) -> DatabaseKind {
    match database {
        Database::Intent => DatabaseKind::Intent,
        Database::Flight => DatabaseKind::Flight,
    }
}

fn upgrade(config: &MigrateConfig, migrator: Migrator, dry_run: bool) -> ExitCode {
    let outcome = if dry_run {
        migrator.inspect(config.database_path())
    } else {
        migrator.upgrade(config.database_path())
    };
    match outcome {
        Ok(status) => {
            output::emit_upgrade(config.output(), config.database(), dry_run, status);
            ExitCode::SUCCESS
        }
        Err(err) => report_port(config.output(), &err),
    }
}

fn verify(config: &MigrateConfig, migrator: Migrator) -> ExitCode {
    let outcome = match config.backup_path() {
        Some(backup) => migrator.verify_backup(config.database_path(), backup),
        None => migrator.verify(config.database_path()),
    };
    match outcome {
        Ok(status) => {
            output::emit_verify(
                config.output(),
                config.database(),
                config.backup_path().is_some(),
                status,
            );
            ExitCode::SUCCESS
        }
        Err(err) => report_port(config.output(), &err),
    }
}

fn report(format: OutputFormat, err: &Error) -> ExitCode {
    output::emit_error(
        format,
        err.code(),
        err.kind().label(),
        err.message(),
        err.remediation(),
    );
    ExitCode::from(err.kind().exit_code())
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
        "STOR-05",
        kind.label(),
        &err.to_string(),
        "verify the snapshot path, schema version and backup before retrying",
    );
    ExitCode::from(kind.exit_code())
}
