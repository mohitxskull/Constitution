//! Result envelope on `stdout` and text diagnostics on `stderr`.

use std::io::{self, Write};
use std::sync::atomic::{AtomicU64, Ordering};

/// Diagnostics dropped because the terminal sink was already closed (passive telemetry).
static DROPPED_DIAGNOSTICS: AtomicU64 = AtomicU64::new(0);

fn record_closed_sink() {
    DROPPED_DIAGNOSTICS.fetch_add(1, Ordering::SeqCst);
}

use crate::cli::OutputFormat;

/// Report a successful bit-exact replay.
pub fn emit_match(format: OutputFormat, actions: usize) {
    let line = match format {
        OutputFormat::Json => format!(
            "{{\"schema_version\":1,\"ok\":true,\"result\":{{\"actions_replayed\":{actions},\"state_match\":true}}}}"
        ),
        OutputFormat::Text => format!("flight replay verified: {actions} actions, state match"),
    };
    write_stdout_line(&line);
}

/// Report a state mismatch without exposing the state bytes.
pub fn emit_mismatch(format: OutputFormat, actions: usize, expected: usize, actual: usize) {
    emit_error(
        format,
        "FSM-05",
        "StateMismatch",
        &format!(
            "replayed {actions} actions but canonical state differs (replayed {actual} bytes, sealed {expected})"
        ),
        "retain the journal and inspect the first divergent action",
    );
}

/// Write one 3-part diagnostic in the requested encoding.
pub fn emit_error(format: OutputFormat, code: &str, kind: &str, message: &str, remediation: &str) {
    match format {
        OutputFormat::Json => {
            let line = format!(
                "{{\"schema_version\":1,\"ok\":false,\"error\":{{\"code\":\"{}\",\"kind\":\"{}\",\"message\":\"{}\",\"remediation\":\"{}\"}}}}",
                escape(code),
                escape(kind),
                escape(message),
                escape(remediation)
            );
            write_stdout_line(&line);
        }
        OutputFormat::Text => {
            write_stderr_line(&format!("[{code}] ({kind}) {message} — {remediation}"));
        }
    }
}

fn escape(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

/// Write one line to `stdout`, explicitly handling a closed stream.
pub fn write_stdout_line(line: &str) {
    let mut handle = io::stdout().lock();
    if writeln!(handle, "{line}").is_err() {
        record_closed_sink();
        if io::stderr().flush().is_err() {
            record_closed_sink();
        }
    }
}

/// Write one line to `stderr`, explicitly handling a closed stream.
pub fn write_stderr_line(line: &str) {
    let mut handle = io::stderr().lock();
    if writeln!(handle, "{line}").is_err() {
        record_closed_sink();
    }
}
