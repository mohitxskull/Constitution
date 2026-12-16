//! Operator CLI composition root (`L3`): wires `demo-adapter-memory` to `demo-engine-control`.

mod cli;
mod config;
mod error;
mod output;
mod run;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match cli::parse(&args) {
        Ok(cli::Invocation::Help(text) | cli::Invocation::Version(text)) => {
            output::write_stdout_line(&text);
            ExitCode::SUCCESS
        }
        Ok(cli::Invocation::Command(cmd)) => run::execute(&cmd),
        Err(err) => {
            output::write_stderr_line(&err.to_string());
            match err.kind() {
                error::ErrorKind::InvalidInput => ExitCode::from(2),
                error::ErrorKind::Auth => ExitCode::from(3),
            }
        }
    }
}
