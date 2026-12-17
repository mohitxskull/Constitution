//! Operator grammar: `demo-replay flight verify --journal-path <DATABASE>
//! [--witness-path <WITNESS>] [--output text|json]`.

use clap::{Arg, Command, error::ErrorKind as ClapErrorKind};

use crate::config::ReplayConfig;
use crate::error::{Error, ErrorKind};

/// Output encoding for the result envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    /// Human-readable line.
    Text,
    /// Versioned JSON envelope.
    Json,
}

/// Parsed invocation.
#[derive(Debug)]
pub enum Invocation {
    /// Zero-I/O help or version text.
    Info(String),
    /// Verify one sealed flight journal.
    Verify(ReplayConfig),
}

/// Canonical command tree.
#[must_use]
pub fn build_command() -> Command {
    Command::new("demo-replay")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Replay a sealed flight journal and verify canonical engine state")
        .after_help(
            "RECOVERY:\n  Exit 5 means the journal diverged or failed to replay. \
             Keep the database and its WAL together; do not retry an external effect.",
        )
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("flight")
                .about("Flight-journal operations")
                .subcommand_required(true)
                .arg_required_else_help(true)
                .subcommand(
                    Command::new("verify")
                        .about("Replay actions and compare the sealed state")
                        .arg(
                            Arg::new("journal-path")
                                .long("journal-path")
                                .value_name("DATABASE")
                                .required(true)
                                .help("Sealed SQLite flight journal"),
                        )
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
                                    "External append-only checkpoint witness that must match the \
                                     sealed audit chain",
                                ),
                        )
                        .arg(
                            Arg::new("output")
                                .long("output")
                                .value_name("FORMAT")
                                .default_value("text")
                                .value_parser(["text", "json"])
                                .help("Output encoding on stdout (text|json)"),
                        ),
                ),
        )
}

/// Parse raw arguments without touching the filesystem.
///
/// # Errors
///
/// Returns a typed diagnostic for unknown or invalid invocations.
pub fn parse(args: &[String]) -> Result<(Invocation, OutputFormat), Error> {
    let requested = requested_output_format(args);
    let matched = match build_command()
        .try_get_matches_from(std::iter::once("demo-replay").chain(args.iter().map(String::as_str)))
    {
        Ok(matched) => matched,
        Err(err)
            if matches!(
                err.kind(),
                ClapErrorKind::DisplayHelp | ClapErrorKind::DisplayVersion
            ) =>
        {
            return Ok((Invocation::Info(err.to_string()), requested));
        }
        Err(err) => {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "CLI-01",
                err.to_string(),
                "run `demo-replay --help` for `<noun> <verb> [flags]` usage",
            ));
        }
    };
    let Some(("flight", flight)) = matched.subcommand() else {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-01",
            "expected `flight` noun",
            "run `demo-replay --help`",
        ));
    };
    let Some(("verify", verify)) = flight.subcommand() else {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-01",
            "expected `verify` verb",
            "run `demo-replay flight --help`",
        ));
    };
    let path = verify.get_one::<String>("journal-path").ok_or_else(|| {
        Error::new(
            ErrorKind::InvalidInput,
            "CLI-03",
            "missing `--journal-path`",
            "supply the sealed database path",
        )
    })?;
    let audit_key_path = verify.get_one::<String>("audit-key-file").ok_or_else(|| {
        Error::new(
            ErrorKind::InvalidInput,
            "CLI-03",
            "missing `--audit-key-file`",
            "supply the 0600 audit key file path",
        )
    })?;
    let output = if verify
        .get_one::<String>("output")
        .is_some_and(|format| format == "json")
    {
        OutputFormat::Json
    } else {
        OutputFormat::Text
    };
    let witness_path = verify.get_one::<String>("witness-path").map(String::as_str);
    Ok((
        Invocation::Verify(ReplayConfig::try_new(path, audit_key_path, witness_path)?),
        output,
    ))
}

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

#[cfg(test)]
mod tests {
    use super::{Invocation, parse};

    /// [SEC-08] Parsing never opens the audit key: a missing path still parses.
    #[test]
    fn parse_defers_audit_key_io_to_the_run_path() {
        let args = vec![
            String::from("flight"),
            String::from("verify"),
            String::from("--journal-path"),
            String::from("/nonexistent/journal.db"),
            String::from("--audit-key-file"),
            String::from("/nonexistent/audit.key"),
        ];
        let (invocation, _) = parse(&args).expect("parse is pure");
        assert!(matches!(invocation, Invocation::Verify(_)));
    }

    /// [CLI-03] Empty and oversized paths are rejected before any file is opened.
    #[test]
    fn parse_rejects_unbounded_paths() {
        for (journal, key, witness) in [
            ("", "/k", None),
            ("/j", "", None),
            (&"j".repeat(4_097), "/k", None),
            ("/j", "/k", Some("")),
            ("/j", "/k", Some(&"w".repeat(4_097))),
        ] {
            let mut args = vec![
                String::from("flight"),
                String::from("verify"),
                String::from("--journal-path"),
                String::from(journal),
                String::from("--audit-key-file"),
                String::from(key),
            ];
            if let Some(witness) = witness {
                args.push(String::from("--witness-path"));
                args.push(String::from(witness));
            }
            assert!(parse(&args).is_err(), "{journal:?} {key:?} {witness:?}");
        }
    }

    /// [WIRE-05] The witness path is carried through parsing without being opened.
    #[test]
    fn parse_carries_witness_path_without_io() {
        let args = vec![
            String::from("flight"),
            String::from("verify"),
            String::from("--journal-path"),
            String::from("/nonexistent/journal.db"),
            String::from("--audit-key-file"),
            String::from("/nonexistent/audit.key"),
            String::from("--witness-path"),
            String::from("/nonexistent/witness.bin"),
        ];
        let (invocation, _) = parse(&args).expect("parse is pure");
        let witness = match invocation {
            Invocation::Verify(config) => config.witness_path().map(std::path::Path::to_path_buf),
            Invocation::Info(_) => None,
        };
        assert_eq!(
            witness.as_deref(),
            Some(std::path::Path::new("/nonexistent/witness.bin"))
        );
    }
}
