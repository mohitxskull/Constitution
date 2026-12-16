//! Resource-first `<bin> <noun> <verb> [flags]` CLI parser with compiled operator recovery help.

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
    /// Zero-I/O help text including compiled operator recovery steps.
    Help(String),
    /// Zero-I/O version metadata.
    Version(String),
    /// Executable operator command.
    Command(ParsedCommand),
}

/// Parse `<bin> <noun> <verb> [flags]` arguments strictly without external I/O.
///
/// # Errors
///
/// Returns a typed [`Error`] on invalid arguments or forbidden flags.
pub fn parse(args: &[String]) -> Result<Invocation, Error> {
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        return Ok(Invocation::Help(help_text()));
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        return Ok(Invocation::Version(format!(
            "demo-ctl {} (edition=2024)",
            env!("CARGO_PKG_VERSION")
        )));
    }
    if args.iter().any(|a| a == "--force") {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-04",
            "`--force` is forbidden: safety interlocks cannot be bypassed; use `--dry-run` and `--confirm-token-file <path>`",
        ));
    }
    let Some(noun) = args.first().map(String::as_str) else {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-01",
            "missing noun; run `demo-ctl --help`",
        ));
    };
    let Some(verb) = args.get(1).map(String::as_str) else {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-01",
            "missing verb; run `demo-ctl --help`",
        ));
    };
    if (noun, verb) != ("actuator", "step") {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "CLI-01",
            format!(
                "unknown command `{noun} {verb}`; expected `demo-ctl actuator step --step-mm <u32>`"
            ),
        ));
    }
    parse_step_flags(args.get(2..).unwrap_or(&[]))
}

fn parse_step_flags(flags: &[String]) -> Result<Invocation, Error> {
    let mut step_mm: Option<u32> = None;
    let mut dry_run = false;
    let mut output = OutputFormat::Text;
    let mut confirm_token_file: Option<String> = None;
    let mut iter = flags.iter();

    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--step-mm" => {
                let raw = iter.next().ok_or_else(|| {
                    Error::new(
                        ErrorKind::InvalidInput,
                        "CLI-03",
                        "`--step-mm` requires a u32 value",
                    )
                })?;
                step_mm = Some(raw.parse::<u32>().map_err(|_| {
                    Error::new(
                        ErrorKind::InvalidInput,
                        "CLI-03",
                        format!("invalid `--step-mm` value `{raw}`"),
                    )
                })?);
            }
            "--dry-run" => dry_run = true,
            "--output" => {
                let raw = iter.next().ok_or_else(|| {
                    Error::new(
                        ErrorKind::InvalidInput,
                        "CLI-02",
                        "`--output` requires `text` or `json`",
                    )
                })?;
                output = match raw.as_str() {
                    "text" => OutputFormat::Text,
                    "json" => OutputFormat::Json,
                    _ => {
                        return Err(Error::new(
                            ErrorKind::InvalidInput,
                            "CLI-02",
                            format!("unsupported `--output {raw}`"),
                        ));
                    }
                };
            }
            "--confirm-token-file" => {
                let path = iter.next().ok_or_else(|| {
                    Error::new(
                        ErrorKind::InvalidInput,
                        "CLI-04",
                        "`--confirm-token-file` requires a path",
                    )
                })?;
                confirm_token_file = Some(path.clone());
            }
            other => {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    "CLI-03",
                    format!(
                        "unknown flag `{other}`; run `demo-ctl --help` for valid unit-suffixed flags"
                    ),
                ));
            }
        }
    }

    let step = step_mm.ok_or_else(|| {
        Error::new(
            ErrorKind::InvalidInput,
            "CLI-03",
            "missing required `--step-mm <u32>`; run `demo-ctl --help`",
        )
    })?;
    Ok(Invocation::Command(ParsedCommand {
        step_mm: step,
        dry_run,
        output,
        confirm_token_file,
    }))
}

fn help_text() -> String {
    String::from(
        "demo-ctl — Critical-systems operator CLI\n\
         \n\
         USAGE:\n\
           demo-ctl actuator step --step-mm <u32> [--dry-run] [--output text|json] [--confirm-token-file <0600-path>]\n\
         \n\
         RECOVERY:\n\
           On exit code 5 (interlock halt), inspect durable journal and run `demo-ctl actuator step --dry-run` before re-arming.",
    )
}
