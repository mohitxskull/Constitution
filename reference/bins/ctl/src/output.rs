//! Pure `stdout` data contract and `stderr` diagnostics writer.

use std::io::{self, Write};

use crate::cli::OutputFormat;

/// Render a successful actuation or dry-run outcome to `stdout`.
pub fn emit_success(format: OutputFormat, step_mm: u32, dry_run: bool, transmitted_count: usize) {
    let line = match format {
        OutputFormat::Json => format!(
            "{{\"schema_version\":1,\"ok\":true,\"data\":{{\"step_mm\":{step_mm},\"dry_run\":{dry_run},\"transmitted_count\":{transmitted_count}}}}}"
        ),
        OutputFormat::Text => format!(
            "STEP_MM  DRY_RUN  TRANSMITTED\n{step_mm:<7}  {dry_run:<7}  {transmitted_count}"
        ),
    };
    write_stdout_line(&line);
}

/// Render a typed error envelope to `stdout` (JSON) or `stderr` (text).
pub fn emit_error(format: OutputFormat, code: &str, kind: &str, message: &str) {
    match format {
        OutputFormat::Json => {
            let line = format!(
                "{{\"schema_version\":1,\"ok\":false,\"error\":{{\"code\":\"{code}\",\"kind\":\"{kind}\",\"message\":\"{message}\"}}}}"
            );
            write_stdout_line(&line);
        }
        OutputFormat::Text => {
            write_stderr_line(&format!("[{code}] ({kind}) {message}"));
        }
    }
}

/// Write one line to `stdout` while explicitly handling I/O failure.
pub fn write_stdout_line(line: &str) {
    let mut handle = io::stdout().lock();
    if writeln!(handle, "{line}").is_err() && io::stderr().flush().is_err() {
        // Both standard output streams are closed; nothing further can be emitted.
    }
}

/// Write one diagnostic line to `stderr`.
pub fn write_stderr_line(line: &str) {
    let mut handle = io::stderr().lock();
    if writeln!(handle, "{line}").is_err() {
        // Terminal stderr sink closed; no further output channel exists.
    }
}
