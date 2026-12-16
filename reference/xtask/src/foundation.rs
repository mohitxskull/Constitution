//! Foundation generator: clone and rename the reference workspace for a new project.
//!
//! The generator materializes the reference tree (never a symlink or `target/`),
//! applies targeted `demo` renames, regenerates the lockfile, public API snapshots,
//! formatting and fixture manifest, and leaves the actual project gate to the caller.

mod cli;
mod copy;
mod derive;
mod error;
mod naming;

#[cfg(test)]
mod tests;

use std::io::{self, Write as _};
use std::path::Path;

use crate::error::Error;

/// Generate a renamed, self-contained foundation workspace at the requested destination.
///
/// # Errors
///
/// Returns a typed diagnostic for an invalid project name or destination, a failed
/// copy, or a derived-artifact regeneration failure.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Error> {
    let options = cli::options(arguments)?;
    let naming = naming::Naming::parse(&options.name)?;
    let destination = cli::destination(root, &options.destination)?;
    copy::materialize(root, &destination, &naming)?;
    derive::refresh(&destination, &naming)?;
    report(&destination)
}

fn report(destination: &Path) -> Result<(), Error> {
    let mut stdout = io::stdout().lock();
    writeln!(
        stdout,
        "generated foundation workspace at {}",
        destination.display()
    )
    .map_err(|err| {
        error::tool(
            format!("cannot report destination: {err}"),
            "ensure stdout is writable",
        )
    })
}
