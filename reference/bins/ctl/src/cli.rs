//! Resource-first `<bin> <noun> <verb> [flags]` CLI built on `clap` builder API (zero proc-macros).

use clap::{Arg, ArgAction, Command, error::ErrorKind as ClapErrorKind};

use crate::error::{Error, ErrorKind};

/// Full version banner including `SemVer`, Git SHA, target triple, and `rustc` (`[CLI-05]`).
const FULL_VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("BUILD_GIT_SHA"),
    " ",
    env!("BUILD_TARGET"),
    " ",
    env!("BUILD_RUSTC_VERSION"),
    ")"
);

/// Output encoding format for `stdout`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    /// Human-readable aligned text.
    Text,
    /// Versioned machine-parseable JSON envelope.
    Json,
}

/// Supported shell completion targets for `completions generate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellTarget {
    /// GNU Bash completion script.
    Bash,
    /// Zsh completion script.
    Zsh,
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
    /// Dedicated local simulation journal and stable nonzero request key.
    pub journal: Option<(String, u64)>,
    /// Optional `SQLite` flight journal for exact replay.
    pub flight_path: Option<String>,
    /// Path to a `0600` audit key file for the flight journal.
    pub audit_key_file: Option<String>,
    /// Optional external witness that anchors the flight checkpoints.
    pub witness_path: Option<String>,
}

/// Top-level CLI invocation result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    /// Zero-I/O help, version, or shell completion output.
    Info(String),
    /// Executable operator command.
    Command(ParsedCommand),
}

/// Detect whether raw CLI arguments requested `--output json` before full parsing.
#[must_use]
pub fn requested_output_format(args: &[String]) -> OutputFormat {
    for window in args.windows(2) {
        if let [flag, value] = window
            && flag == "--output"
            && value == "json"
        {
            return OutputFormat::Json;
        }
    }
    if args.iter().any(|arg| arg == "--output=json") {
        return OutputFormat::Json;
    }
    OutputFormat::Text
}

/// Construct the canonical `clap` command tree (`<bin> <noun> <verb> [flags]`).
#[must_use]
pub fn build_command() -> Command {
    Command::new("demo-ctl")
        .version(FULL_VERSION)
        .about("Critical-systems operator CLI")
        .after_help(
            "RECOVERY:\n  On exit code 5 (interlock halt), inspect durable journal and run \
             `demo-ctl actuator step --dry-run` before re-arming.",
        )
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(build_actuator_subcommand())
        .subcommand(build_completions_subcommand())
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
                    Arg::new("journal-path")
                        .long("journal-path")
                        .requires("command-id")
                        .value_name("DATABASE")
                        .help("Dedicated SQLite simulation file in a trusted directory. Retry with the original ID and parameters."),
                )
                .arg(
                    Arg::new("command-id")
                        .long("command-id")
                        .requires("journal-path")
                        .value_parser(clap::value_parser!(u64).range(1..))
                        .help("Stable nonzero idempotency key for this journal"),
                )
                .arg(
                    Arg::new("flight-path")
                        .long("flight-path")
                        .requires("audit-key-file")
                        .value_name("DATABASE")
                        .help("Record engine inputs and the final state in a new SQLite flight journal"),
                )
                .arg(
                    Arg::new("audit-key-file")
                        .long("audit-key-file")
                        .requires("flight-path")
                        .value_name("PATH")
                        .help("Path to a 0600 audit key file for the flight journal (32 bytes; never key material on argv)"),
                )
                .arg(
                    Arg::new("witness-path")
                        .long("witness-path")
                        .requires("flight-path")
                        .value_name("PATH")
                        .help(
                            "Owner-only external witness that anchors flight checkpoints; \
                             created with a fresh journal and reconciled when behind",
                        ),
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
                        .help(
                            "Path to a 0600 single-use confirmation token: 64 lowercase hex \
                             characters of SHA-256 over `demo-ctl/confirm/v1\\0` + command id \
                             (8-byte BE) + step-mm (4-byte BE). Consumed on acceptance; never \
                             raw token on argv",
                        ),
                ),
        )
}

fn build_completions_subcommand() -> Command {
    Command::new("completions")
        .about("Shell completion script operations")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("generate")
                .about("Print a shell completion snippet with zero disk or network I/O")
                .arg(
                    Arg::new("shell")
                        .value_name("SHELL")
                        .required(true)
                        .value_parser(["bash", "zsh"])
                        .help("Target shell (bash|zsh)"),
                ),
        )
}

/// Parse `<bin> <noun> <verb> [flags]` arguments strictly without external I/O.
///
/// # Errors
///
/// Returns a typed [`Error`] on invalid arguments or forbidden flags.
pub fn parse(args: &[String]) -> Result<Invocation, Error> {
    if args.iter().any(|arg| arg == "--force") {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-04",
            "`--force` is forbidden: safety interlocks cannot be bypassed",
            "use `--dry-run` and `--confirm-token-file <0600-path>` instead",
        ));
    }
    let full_args = std::iter::once(String::from("demo-ctl")).chain(args.iter().cloned());
    let matches = match build_command().try_get_matches_from(full_args) {
        Ok(matched) => matched,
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
                "run `demo-ctl --help` for valid `<noun> <verb> [flags]` usage",
            ));
        }
    };
    match matches.subcommand() {
        Some(("actuator", actuator_matches)) => parse_actuator(actuator_matches),
        Some(("completions", completions_matches)) => parse_completions(completions_matches),
        _ => Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-01",
            "unknown noun subcommand",
            "run `demo-ctl --help`",
        )),
    }
}

fn parse_actuator(actuator_matches: &clap::ArgMatches) -> Result<Invocation, Error> {
    let Some(("step", step_matches)) = actuator_matches.subcommand() else {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-01",
            "expected `step` verb under `actuator`",
            "run `demo-ctl actuator --help`",
        ));
    };
    let step_mm = *step_matches.get_one::<u32>("step-mm").ok_or_else(|| {
        Error::new(
            ErrorKind::InvalidInput,
            "CLI-03",
            "missing `--step-mm`",
            "supply `--step-mm <MILLIMETERS>`",
        )
    })?;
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
        journal: step_matches
            .get_one::<String>("journal-path")
            .cloned()
            .zip(step_matches.get_one::<u64>("command-id").copied()),
        flight_path: step_matches.get_one::<String>("flight-path").cloned(),
        audit_key_file: step_matches.get_one::<String>("audit-key-file").cloned(),
        witness_path: step_matches.get_one::<String>("witness-path").cloned(),
    }))
}

fn parse_completions(completions_matches: &clap::ArgMatches) -> Result<Invocation, Error> {
    let Some(("generate", generate_matches)) = completions_matches.subcommand() else {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-01",
            "expected `generate` verb under `completions`",
            "run `demo-ctl completions --help`",
        ));
    };
    let shell = match generate_matches
        .get_one::<String>("shell")
        .map(String::as_str)
    {
        Some("bash") => ShellTarget::Bash,
        Some("zsh") => ShellTarget::Zsh,
        _ => {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "CLI-05",
                "unsupported shell target",
                "pass `bash` or `zsh`",
            ));
        }
    };
    Ok(Invocation::Info(render_completion_script(shell)))
}

fn render_completion_script(shell: ShellTarget) -> String {
    match shell {
        ShellTarget::Bash => String::from(
            "_demo_ctl() { COMPREPLY=( $(compgen -W \"actuator completions\" -- \"${COMP_WORDS[COMP_CWORD]}\") ); }\ncomplete -F _demo_ctl demo-ctl",
        ),
        ShellTarget::Zsh => {
            String::from("#compdef demo-ctl\n_arguments '1:noun:(actuator completions)'")
        }
    }
}
