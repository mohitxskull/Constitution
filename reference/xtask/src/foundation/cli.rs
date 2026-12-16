//! `cargo xtask new` option parsing and destination policy.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::Error;

use super::error;

/// Parsed options for the `new` subcommand.
pub(super) struct Options {
    /// Kebab-case project name.
    pub(super) name: String,
    /// Destination directory as typed by the operator.
    pub(super) destination: String,
}

/// Parse `--name` and `--destination`, rejecting unknown or repeated flags.
pub(super) fn options(arguments: &[String]) -> Result<Options, Error> {
    let mut name = None;
    let mut destination = None;
    let mut arguments = arguments.iter();
    while let Some(flag) = arguments.next() {
        let value = arguments
            .next()
            .ok_or_else(|| error::usage(format!("`{flag}` requires a value")))?;
        match flag.as_str() {
            "--name" => assign(&mut name, value, flag)?,
            "--destination" => assign(&mut destination, value, flag)?,
            _ => return Err(error::usage(format!("unknown option `{flag}`"))),
        }
    }
    Ok(Options {
        name: name.ok_or_else(|| error::usage("missing required `--name`"))?,
        destination: destination.ok_or_else(|| error::usage("missing required `--destination`"))?,
    })
}

fn assign(slot: &mut Option<String>, value: &str, flag: &str) -> Result<(), Error> {
    if slot.replace(value.to_owned()).is_some() {
        return Err(error::usage(format!("`{flag}` is repeated")));
    }
    Ok(())
}

/// Resolve and validate the destination directory.
pub(super) fn destination(root: &Path, raw: &str) -> Result<PathBuf, Error> {
    let path = absolute(Path::new(raw))?;
    let root = absolute(root)?;
    if path == Path::new("/") || path.parent().is_none() {
        return Err(error::policy(format!(
            "destination {} is a filesystem root",
            path.display()
        )));
    }
    if path.starts_with(&root) {
        return Err(error::policy(format!(
            "destination {} is inside the reference workspace {}",
            path.display(),
            root.display()
        )));
    }
    if path.exists() {
        if !path.is_dir() {
            return Err(error::policy(format!(
                "destination {} exists and is not a directory",
                path.display()
            )));
        }
        let mut entries = fs::read_dir(&path).map_err(|err| {
            error::tool(
                format!("cannot read {}: {err}", path.display()),
                "check destination permissions",
            )
        })?;
        if entries.next().is_some() {
            return Err(error::policy(format!(
                "destination {} exists and is non-empty",
                path.display()
            )));
        }
    }
    Ok(path)
}

fn absolute(path: &Path) -> Result<PathBuf, Error> {
    std::path::absolute(path)
        .map_err(|err| error::policy(format!("cannot resolve {}: {err}", path.display())))
}
