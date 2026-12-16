//! Pure `stdout` data contract and `stderr` diagnostics writer with strict JSON string escaping.

use std::io::{self, Write};
use std::sync::atomic::{AtomicU64, Ordering};

/// Diagnostics dropped because the terminal sink was already closed (passive telemetry).
static DROPPED_DIAGNOSTICS: AtomicU64 = AtomicU64::new(0);

fn record_closed_sink() {
    DROPPED_DIAGNOSTICS.fetch_add(1, Ordering::SeqCst);
}

use crate::cli::OutputFormat;

/// Render a successful actuation or dry-run outcome to `stdout`.
pub fn emit_success(format: OutputFormat, step_mm: u32, dry_run: bool, transmitted_count: usize) {
    let line = match format {
        OutputFormat::Json => format!(
            "{{\"schema_version\":1,\"ok\":true,\"result\":{{\"step_mm\":{step_mm},\"dry_run\":{dry_run},\"transmitted_count\":{transmitted_count}}}}}"
        ),
        OutputFormat::Text => format!(
            "STEP_MM  DRY_RUN  TRANSMITTED\n{step_mm:<7}  {dry_run:<7}  {transmitted_count}"
        ),
    };
    write_stdout_line(&line);
}

/// Render a typed 3-part error envelope to `stdout` (JSON) or `stderr` (text) (`[CLI-02]`).
pub fn emit_error(format: OutputFormat, code: &str, kind: &str, message: &str, remediation: &str) {
    match format {
        OutputFormat::Json => {
            let escaped_code = escape_json_str(code);
            let escaped_kind = escape_json_str(kind);
            let escaped_message = escape_json_str(message);
            let escaped_remediation = escape_json_str(remediation);
            let line = format!(
                "{{\"schema_version\":1,\"ok\":false,\"error\":{{\"code\":\"{escaped_code}\",\"kind\":\"{escaped_kind}\",\"message\":\"{escaped_message}\",\"remediation\":\"{escaped_remediation}\"}}}}"
            );
            write_stdout_line(&line);
        }
        OutputFormat::Text => {
            write_stderr_line(&format!("[{code}] ({kind}) {message} — {remediation}"));
        }
    }
}

/// Escape control characters, quotes, and backslashes for RFC 8259 JSON strings.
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
            c if c.is_control() => out.push(' '),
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

    #[test]
    fn escape_json_str_escapes_quotes_backslashes_and_newlines() {
        assert_eq!(
            escape_json_str("bad \"val\" \\ \n"),
            "bad \\\"val\\\" \\\\ \\n"
        );
    }
}
