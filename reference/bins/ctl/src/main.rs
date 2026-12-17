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
        Err(err) => output::emit_error(requested_output, &err.diagnostic()),
    }
}
