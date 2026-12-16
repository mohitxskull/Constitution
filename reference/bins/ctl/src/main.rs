//! Operator CLI composition root (`L3`): wires `demo-adapter-memory` to `demo-engine-control`.

mod cli;
mod config;
mod error;
mod flight;
mod output;
mod run;
mod startup;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let requested_output = cli::requested_output_format(&args);
    match cli::parse(&args) {
        Ok(cli::Invocation::Info(text)) => {
            output::write_stdout_line(text.trim_end());
            ExitCode::SUCCESS
        }
        Ok(cli::Invocation::Command(command)) => run::execute(&command),
        Err(err) => {
            let kind_label = match err.kind() {
                error::ErrorKind::InvalidInput => "InvalidInput",
                error::ErrorKind::Auth => "Auth",
                error::ErrorKind::Operational => "Operational",
            };
            output::emit_error(
                requested_output,
                err.code(),
                kind_label,
                err.message(),
                err.remediation(),
            );
            match err.kind() {
                error::ErrorKind::InvalidInput => ExitCode::from(2),
                error::ErrorKind::Auth => ExitCode::from(3),
                error::ErrorKind::Operational => ExitCode::from(5),
            }
        }
    }
}
