//! Pure `stdout` data contract and `stderr` diagnostics for `demo-migrate`.

use std::io::{self, Write};
use std::sync::atomic::{AtomicU64, Ordering};

use demo_adapter_sqlite::MigrationStatus;

use crate::cli::{Database, OutputFormat};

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

/// Render a typed 3-part error envelope (`[CLI-02]`).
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

fn escape_json_str(raw: &str) -> String {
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
