//! Pure `stdout` data contract and `stderr` diagnostics for `demo-migrate`.
//!
//! # Design Decisions
//!
//! `[CLI-02]` defines one envelope and stream-purity contract for every `L3`
//! binary, but §1.2 gives each `bins/<role>` its own crate and no shared `L3`
//! support crate exists. The envelope and escaping contract is implemented per
//! binary, marked `Keep in sync with` its siblings; unused surface is omitted per
//! `[LINT-02]`. A new workspace crate would be an architecture change under
//! §1.4, not a local refactor.

use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};

use demo_adapter_sqlite::MigrationStatus;

use crate::cli::{Database, OutputFormat};
use crate::error::Diagnostic;

// Keep in sync with bins/ctl/src/output.rs and bins/replay/src/output.rs.

/// Diagnostics dropped because the terminal sink was already closed.
static DROPPED_DIAGNOSTICS: AtomicU64 = AtomicU64::new(0);

fn record_closed_sink() {
    DROPPED_DIAGNOSTICS.fetch_add(1, Ordering::SeqCst);
}

/// Render one upgrade outcome.
pub fn emit_upgrade(
    format: OutputFormat,
    database: Database,
    dry_run: bool,
    status: MigrationStatus,
) {
    let line = match format {
        OutputFormat::Json => format!(
            "{{\"schema_version\":1,\"ok\":true,\"result\":{{\"database\":\"{}\",\"verb\":\"upgrade\",\"current_version\":{},\"target_version\":{},\"dry_run\":{dry_run}}}}}",
            database.label(),
            status.current(),
            status.target()
        ),
        OutputFormat::Text => format!(
            "DATABASE  VERB     CURRENT  TARGET  DRY_RUN\n{:<8}  {:<7}  {:<7}  {:<6}  {dry_run}",
            database.label(),
            "upgrade",
            status.current(),
            status.target()
        ),
    };
    write_stdout_line(&line);
}

/// Render one verification outcome, including an optional backup comparison.
pub fn emit_verify(
    format: OutputFormat,
    database: Database,
    backup: bool,
    status: MigrationStatus,
) {
    let line = match format {
        OutputFormat::Json => format!(
            "{{\"schema_version\":1,\"ok\":true,\"result\":{{\"database\":\"{}\",\"verb\":\"verify\",\"backup\":{backup},\"version\":{}}}}}",
            database.label(),
            status.current()
        ),
        OutputFormat::Text => format!(
            "DATABASE  VERB    BACKUP  VERSION\n{:<8}  {:<6}  {:<6}  {}",
            database.label(),
            "verify",
            backup,
            status.current()
        ),
    };
    write_stdout_line(&line);
}

/// Render one typed diagnostic and return its `[CLI-05]` exit code.
///
/// JSON envelopes go to `stdout`; human text goes to `stderr` (`[CLI-02]`).
/// Every non-zero exit path must return this value so no failure can leave the
/// operator with an empty stream.
pub fn emit_error(format: OutputFormat, diagnostic: &Diagnostic<'_>) -> ExitCode {
    match format {
        OutputFormat::Json => {
            let line = format!(
                "{{\"schema_version\":1,\"ok\":false,\"error\":{{\"code\":\"{}\",\"kind\":\"{}\",\"message\":\"{}\",\"remediation\":\"{}\"}}}}",
                escape_json_str(diagnostic.code),
                escape_json_str(diagnostic.kind),
                escape_json_str(diagnostic.message),
                escape_json_str(diagnostic.remediation)
            );
            write_stdout_line(&line);
        }
        OutputFormat::Text => {
            write_stderr_line(&format!(
                "[{}] ({}) {} — {}",
                diagnostic.code, diagnostic.kind, diagnostic.message, diagnostic.remediation
            ));
        }
    }
    ExitCode::from(diagnostic.class.code())
}

/// Escape one string for an RFC 8259 JSON string literal.
///
/// Quote and backslash use their mandatory short escapes, `\n`/`\r`/`\t` keep
/// their readable forms, and every other control character (`0x00..=0x1F` and
/// `0x7F`) becomes `\u00xx` so no raw control byte can reach the wire.
#[must_use]
pub fn escape_json_str(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let escape = format!("\\u{:04x}", u32::from(c));
                out.push_str(&escape);
            }
            c => out.push(c),
        }
    }
    out
}

/// Write one line to `stdout` while explicitly handling I/O failure.
pub fn write_stdout_line(line: &str) {
    let mut handle = io::stdout().lock();
    if writeln!(handle, "{line}").is_err() {
        record_closed_sink();
        if io::stderr().flush().is_err() {
            record_closed_sink();
        }
    }
}

/// Write one diagnostic line to `stderr`.
pub fn write_stderr_line(line: &str) {
    let mut handle = io::stderr().lock();
    if writeln!(handle, "{line}").is_err() {
        record_closed_sink();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every control character, quote and backslash must survive a JSON parser.
    #[test]
    fn escape_json_str_round_trips_every_control_character() {
        let mut raw = String::new();
        for code in 0_u32..=0x1F {
            raw.push(char::from_u32(code).expect("C0 code point is a scalar value"));
        }
        raw.push(char::from_u32(0x7F).expect("DEL is a scalar value"));
        raw.push('"');
        raw.push('\\');
        raw.push_str("plain");
        let document = format!("\"{}\"", escape_json_str(&raw));
        let decoded: String = serde_json::from_str(&document).expect("valid RFC 8259 string");
        assert_eq!(decoded, raw);
    }
}
