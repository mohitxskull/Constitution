//! Resource-first `<bin> <noun> <verb> [flags]` CLI built on `clap` builder API (zero proc-macros).

use clap::{Arg, ArgAction, Command, error::ErrorKind as ClapErrorKind};

use crate::error::{Error, ErrorKind};

/// Output encoding format for `stdout`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    /// Human-readable aligned text.
    Text,
    /// Versioned machine-parseable JSON envelope.
    Json,
}

/// Parsed operator command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCommand {
    /// Target displacement in millimeters.
    pub step_mm: u32,
    /// Preview state transition and blast radius without side effects.
    pub dry_run: bool,
    /// Output format (`text` or `json`).
    pub output: OutputFormat,
    /// Optional path to a `0600` confirmation token file (never raw token on `argv`).
    pub confirm_token_file: Option<String>,
}

/// Top-level CLI invocation result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    /// Zero-I/O help or version output rendered by `clap`.
    Info(String),
    /// Executable operator command.
    Command(ParsedCommand),
}

/// Construct the canonical `clap` command tree (`<bin> <noun> <verb> [flags]`).
#[must_use]
pub fn build_command() -> Command {
    Command::new("demo-ctl")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Critical-systems operator CLI")
        .after_help(
            "RECOVERY:\n  On exit code 5 (interlock halt), inspect durable journal and run \
             `demo-ctl actuator step --dry-run` before re-arming.",
        )
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(build_actuator_subcommand())
}

fn build_actuator_subcommand() -> Command {
    Command::new("actuator")
        .about("Actuator control operations")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("step")
                .about("Execute or preview a validated displacement step")
                .arg(
                    Arg::new("step-mm")
                        .long("step-mm")
                        .value_name("MILLIMETERS")
                        .required(true)
                        .value_parser(clap::value_parser!(u32))
                        .help("Target displacement in millimeters (u32)"),
                )
                .arg(
                    Arg::new("dry-run")
                        .long("dry-run")
                        .action(ArgAction::SetTrue)
                        .help("Preview state transition and blast radius without side effects"),
                )
                .arg(
                    Arg::new("output")
                        .long("output")
                        .value_name("FORMAT")
                        .default_value("text")
                        .value_parser(["text", "json"])
                        .help("Output encoding on stdout (text|json)"),
                )
                .arg(
                    Arg::new("confirm-token-file")
                        .long("confirm-token-file")
                        .value_name("PATH")
                        .help("Path to a 0600 confirmation token file (never raw token on argv)"),
                ),
        )
}

/// Parse `<bin> <noun> <verb> [flags]` arguments strictly without external I/O.
///
/// # Errors
///
/// Returns a typed [`Error`] on invalid arguments or forbidden flags.
pub fn parse(args: &[String]) -> Result<Invocation, Error> {
    if args.iter().any(|a| a == "--force") {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-04",
            "`--force` is forbidden: safety interlocks cannot be bypassed; use `--dry-run` and `--confirm-token-file <path>`",
        ));
    }
    let full_args = std::iter::once(String::from("demo-ctl")).chain(args.iter().cloned());
    let matches = match build_command().try_get_matches_from(full_args) {
        Ok(m) => m,
        Err(err) => {
            if matches!(
                err.kind(),
                ClapErrorKind::DisplayHelp | ClapErrorKind::DisplayVersion
            ) {
                return Ok(Invocation::Info(err.to_string()));
            }
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "CLI-01",
                err.to_string(),
            ));
        }
    };
    let Some(("actuator", actuator_matches)) = matches.subcommand() else {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-01",
            "expected `actuator` noun; run `demo-ctl --help`",
        ));
    };
    let Some(("step", step_matches)) = actuator_matches.subcommand() else {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-01",
            "expected `step` verb; run `demo-ctl actuator --help`",
        ));
    };
    let step_mm = *step_matches
        .get_one::<u32>("step-mm")
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "CLI-03", "missing `--step-mm`"))?;
    let dry_run = step_matches.get_flag("dry-run");
    let output = match step_matches.get_one::<String>("output").map(String::as_str) {
        Some("json") => OutputFormat::Json,
        _ => OutputFormat::Text,
    };
    let confirm_token_file = step_matches
        .get_one::<String>("confirm-token-file")
        .cloned();
    Ok(Invocation::Command(ParsedCommand {
        step_mm,
        dry_run,
        output,
        confirm_token_file,
    }))
}
