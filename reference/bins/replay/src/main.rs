//! Flight-journal replay composition root (`[FSM-05]`).

mod cli;
mod config;
mod error;
mod output;
mod run;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match cli::parse(&args) {
        Ok((cli::Invocation::Info(text), _)) => {
            output::write_stdout_line(text.trim_end());
            ExitCode::SUCCESS
        }
        Ok((cli::Invocation::Verify(config), format)) => run::execute(&config, format),
        Err(err) => {
            output::emit_error(
                cli::requested_output_format(&args),
                err.code(),
                "InvalidInput",
                err.message(),
                err.remediation(),
            );
            match err.kind() {
                error::ErrorKind::InvalidInput => ExitCode::from(2),
            }
        }
    }
}
