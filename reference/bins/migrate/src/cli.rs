//! Resource-first `<bin> <noun> <verb> [flags]` grammar on the clap builder API.

use clap::{Arg, ArgAction, Command, error::ErrorKind as ClapErrorKind};

use crate::error::{Error, ErrorKind};

/// Output encoding on `stdout`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    /// Human-readable aligned text.
    Text,
    /// Versioned machine-parseable JSON envelope.
    Json,
}

/// Database family selected by the noun.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Database {
    /// Intent journal.
    Intent,
    /// Flight journal and audit chain.
    Flight,
}

impl Database {
    /// Stable lowercase label used in output envelopes.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Intent => "intent",
            Self::Flight => "flight",
        }
    }
}

/// Action selected by the verb.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Apply forward migrations; `dry_run` only inspects.
    Upgrade {
        /// Report the planned version change without writing.
        dry_run: bool,
    },
    /// Verify schema integrity and optionally a backup.
    Verify {
        /// A backup path was supplied.
        backup: bool,
    },
}

/// Parsed operator command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCommand {
    /// Database family.
    pub database: Database,
    /// Requested action.
    pub action: Action,
    /// Live database path.
    pub database_path: String,
    /// Optional backup path for verification.
    pub backup_path: Option<String>,
    /// Required owner-only key path for flight commands.
    pub audit_key_file: Option<String>,
    /// Optional owner-only external witness for flight checkpoint chains.
    pub witness_path: Option<String>,
    /// Output encoding.
    pub output: OutputFormat,
}

/// Top-level CLI invocation.
#[derive(Debug)]
pub enum Invocation {
    /// Zero-I/O help or version text.
    Info(String),
    /// Executable operator command.
    Command(ParsedCommand),
}

/// Construct the canonical `<bin> <noun> <verb> [flags]` command tree.
#[must_use]
pub fn build_command() -> Command {
    Command::new("demo-migrate")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Offline schema migration and backup verification for local journals")
        .after_help(
            "EXIT CODES:\n  0 success\n  2 invalid input or configuration\n  3 audit key rejected\n  4 storage failure\n  5 schema, checksum or backup mismatch\n\nRECOVERY:\n  Keep the database and its WAL together; verify a backup before restoring it.",
        )
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(database_command(Database::Intent))
        .subcommand(database_command(Database::Flight))
}

fn database_command(database: Database) -> Command {
    Command::new(database.label())
        .about(match database {
            Database::Intent => "Intent journal schema",
            Database::Flight => "Flight journal and audit-chain schema",
        })
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(upgrade_command(database))
        .subcommand(verify_command(database))
}

fn upgrade_command(database: Database) -> Command {
    let command = Command::new("upgrade")
        .about("Apply forward migrations transactionally")
        .arg(database_path())
        .arg(output())
        .arg(
            Arg::new("dry-run")
                .long("dry-run")
                .action(ArgAction::SetTrue)
                .help("Show the version change without writing"),
        );
    keyed(command, database)
}

fn verify_command(database: Database) -> Command {
    let command = Command::new("verify")
        .about("Verify checksums, object inventory and an optional backup")
        .arg(database_path())
        .arg(
            Arg::new("backup-path")
                .long("backup-path")
                .value_name("DATABASE")
                .help("Optional backup database to validate against the live schema"),
        )
        .arg(output());
    keyed(command, database)
}

fn keyed(command: Command, database: Database) -> Command {
    match database {
        Database::Intent => command,
        Database::Flight => command
            .arg(
                Arg::new("audit-key-file")
                    .long("audit-key-file")
                    .value_name("PATH")
                    .required(true)
                    .help("Path to a 0600 audit key file (32 bytes; never key material on argv)"),
            )
            .arg(
                Arg::new("witness-path")
                    .long("witness-path")
                    .value_name("WITNESS")
                    .help(
                        "Owner-only external witness that must match the flight checkpoint chain; \
                         a committed checkpoint it never received is reconciled",
                    ),
            ),
    }
}

fn database_path() -> Arg {
    Arg::new("database-path")
        .long("database-path")
        .value_name("DATABASE")
        .required(true)
        .help("SQLite database to migrate or verify")
}

fn output() -> Arg {
    Arg::new("output")
        .long("output")
        .value_name("FORMAT")
        .default_value("text")
        .value_parser(["text", "json"])
        .help("Output encoding on stdout (text|json)")
}

/// Detect `--output json` before full parsing so diagnostics keep their format.
#[must_use]
pub fn requested_output_format(args: &[String]) -> OutputFormat {
    if args
        .windows(2)
        .any(|window| matches!(window, [flag, value] if flag == "--output" && value == "json"))
        || args.iter().any(|arg| arg == "--output=json")
    {
        OutputFormat::Json
    } else {
        OutputFormat::Text
    }
}

/// Parse `<bin> <noun> <verb> [flags]` strictly without filesystem I/O.
///
/// # Errors
///
/// Returns a typed [`Error`] for invalid or forbidden arguments.
pub fn parse(args: &[String]) -> Result<Invocation, Error> {
    if args.iter().any(|arg| arg == "--force") {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-04",
            "`--force` is forbidden: migrations are forward-only",
            "take and verify a backup before upgrading",
        ));
    }
    let full = std::iter::once(String::from("demo-migrate")).chain(args.iter().cloned());
    let matches = match build_command().try_get_matches_from(full) {
        Ok(matches) => matches,
        Err(err)
            if matches!(
                err.kind(),
                ClapErrorKind::DisplayHelp | ClapErrorKind::DisplayVersion
            ) =>
        {
            return Ok(Invocation::Info(err.to_string()));
        }
        Err(err) => {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "CLI-01",
                err.to_string(),
                "run `demo-migrate --help` for `<noun> <verb> [flags]` usage",
            ));
        }
    };
    let Some((noun, noun_matches)) = matches.subcommand() else {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-01",
            "missing noun subcommand",
            "choose `intent` or `flight`",
        ));
    };
    let database = match noun {
        "intent" => Database::Intent,
        "flight" => Database::Flight,
        _ => {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "CLI-01",
                "unknown noun subcommand",
                "choose `intent` or `flight`",
            ));
        }
    };
    let Some((verb, verb_matches)) = noun_matches.subcommand() else {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-01",
            "missing verb subcommand",
            "choose `upgrade` or `verify`",
        ));
    };
    Ok(Invocation::Command(leaf(database, verb, verb_matches)?))
}

fn leaf(
    database: Database,
    verb: &str,
    verb_matches: &clap::ArgMatches,
) -> Result<ParsedCommand, Error> {
    let (action, backup_path) = match verb {
        "upgrade" => (
            Action::Upgrade {
                dry_run: verb_matches.get_flag("dry-run"),
            },
            None,
        ),
        "verify" => {
            let backup_path = verb_matches.get_one::<String>("backup-path").cloned();
            (
                Action::Verify {
                    backup: backup_path.is_some(),
                },
                backup_path,
            )
        }
        _ => {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "CLI-01",
                "unknown verb subcommand",
                "choose `upgrade` or `verify`",
            ));
        }
    };
    let database_path = verb_matches
        .get_one::<String>("database-path")
        .cloned()
        .ok_or_else(|| {
            Error::new(
                ErrorKind::InvalidInput,
                "CLI-03",
                "missing `--database-path`",
                "supply the database path",
            )
        })?;
    let audit_key_file = match database {
        Database::Flight => verb_matches.get_one::<String>("audit-key-file").cloned(),
        Database::Intent => None,
    };
    let witness_path = match database {
        Database::Flight => verb_matches.get_one::<String>("witness-path").cloned(),
        Database::Intent => None,
    };
    let output = match verb_matches.get_one::<String>("output").map(String::as_str) {
        Some("json") => OutputFormat::Json,
        _ => OutputFormat::Text,
    };
    Ok(ParsedCommand {
        database,
        action,
        database_path,
        backup_path,
        audit_key_file,
        witness_path,
        output,
    })
}
