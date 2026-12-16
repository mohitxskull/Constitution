//! Offline schema migration and backup verification composition root (`L3`).

mod cli;
mod config;
mod error;
mod output;
mod run;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let requested = cli::requested_output_format(&args);
    match cli::parse(&args) {
        Ok(cli::Invocation::Info(text)) => {
            output::write_stdout_line(text.trim_end());
            ExitCode::SUCCESS
        }
        Ok(cli::Invocation::Command(command)) => run::execute(&command),
        Err(err) => {
            output::emit_error(
                requested,
                err.code(),
                err.kind().label(),
                err.message(),
                err.remediation(),
            );
            ExitCode::from(err.kind().exit_code())
        }
    }
}
