//! Materialization of the reference workspace with targeted renaming.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use super::error;
use super::naming::{self, Naming};
use crate::error::Error;

/// Shipped example repository URL that every adopter must replace.
const EXAMPLE_REPOSITORY: &str = "https://github.com/example/critical-systems-rust-reference";

/// Marker written in place of the example repository URL.
const REPOSITORY_PLACEHOLDER: &str = "https://github.com/CHANGE-ME";

/// Clone `source` into `destination`, rewriting UTF-8 text and path components.
pub(super) fn materialize(source: &Path, destination: &Path, naming: &Naming) -> Result<(), Error> {
    fs::create_dir_all(destination).map_err(|err| {
        error::tool(
            format!("cannot create {}: {err}", destination.display()),
            "check destination permissions",
        )
    })?;
    let mut pending = vec![(source.to_path_buf(), destination.to_path_buf())];
    while let Some((directory, target)) = pending.pop() {
        for entry in fs::read_dir(&directory).map_err(|err| read_error(&directory, &err))? {
            let entry = entry.map_err(|err| read_error(&directory, &err))?;
            handle_entry(&entry, &target, &mut pending, naming, source)?;
        }
    }
    let version = pinned_version(destination)?;
    rewrite_readme(destination, naming, &version)?;
    write_changelog(destination, &version)
}

fn handle_entry(
    entry: &fs::DirEntry,
    target: &Path,
    pending: &mut Vec<(PathBuf, PathBuf)>,
    naming: &Naming,
    source: &Path,
) -> Result<(), Error> {
    let path = entry.path();
    let name = entry.file_name();
    let file_type = entry.file_type().map_err(|err| read_error(&path, &err))?;
    if file_type.is_dir() && excluded_dir(&name) {
        return Ok(());
    }
    if !file_type.is_dir() && excluded_file(&name, &path, source) {
        return Ok(());
    }
    let relative = path.strip_prefix(source).map_err(|err| {
        error::tool(
            format!(
                "cannot relativize {} against {}: {err}",
                path.display(),
                source.display()
            ),
            "materialize from the workspace root",
        )
    })?;
    let output = target.join(renamed(&name, naming)?);
    if file_type.is_dir() {
        fs::create_dir_all(&output).map_err(|err| {
            error::tool(
                format!("cannot create {}: {err}", output.display()),
                "check destination permissions",
            )
        })?;
        pending.push((path, output));
    } else if file_type.is_file() || file_type.is_symlink() {
        materialize_file(&path, &output, naming, verbatim(relative, &name))?;
    }
    Ok(())
}

fn read_error(path: &Path, err: &std::io::Error) -> Error {
    error::tool(
        format!("cannot read {}: {err}", path.display()),
        "check source permissions",
    )
}

/// Build outputs and VCS metadata are regenerated or forbidden.
fn excluded_dir(name: &OsStr) -> bool {
    matches!(name.to_str(), Some("target" | ".git"))
}

/// Only the workspace-root lockfile is regenerated; nested lockfiles belong to the
/// isolated `assurance/` and `fuzz/` workspaces and are preserved.
fn excluded_file(name: &OsStr, path: &Path, source: &Path) -> bool {
    name == OsStr::new("Cargo.lock") && path.parent().is_some_and(|directory| directory == source)
}

/// Lockfiles and the generator's own sources are copied byte-for-byte.
fn verbatim(relative: &Path, name: &OsStr) -> bool {
    name == OsStr::new("Cargo.lock") || generator_source(relative)
}

/// The generator's text contains the `demo` grammar it substitutes; rewriting it
/// would corrupt the substitution patterns it applies to the next project.
fn generator_source(relative: &Path) -> bool {
    relative == Path::new("xtask/src/foundation.rs")
        || relative.starts_with(Path::new("xtask/src/foundation"))
}

/// Rewrite one path component with the ordered project substitutions.
fn renamed(name: &OsStr, naming: &Naming) -> Result<String, Error> {
    let text = name.to_str().ok_or_else(|| {
        error::policy(format!(
            "non-UTF-8 workspace entry `{}`",
            name.to_string_lossy()
        ))
    })?;
    Ok(naming::substitute(text, naming))
}

/// Copy one file, rewriting UTF-8 text and preserving binary bytes verbatim.
fn materialize_file(
    source: &Path,
    destination: &Path,
    naming: &Naming,
    verbatim: bool,
) -> Result<(), Error> {
    let bytes = fs::read(source).map_err(|err| {
        error::tool(
            format!("cannot read {}: {err}", source.display()),
            "check source permissions and symlink targets",
        )
    })?;
    let output = if verbatim {
        bytes
    } else {
        match std::str::from_utf8(&bytes) {
            Ok(text) => rewrite(text, naming).into_bytes(),
            Err(_) => bytes,
        }
    };
    fs::write(destination, output).map_err(|err| {
        error::tool(
            format!("cannot write {}: {err}", destination.display()),
            "check destination permissions",
        )
    })
}

/// Apply project substitutions plus the adopter-owned repository placeholder.
fn rewrite(text: &str, naming: &Naming) -> String {
    let text = naming::substitute(text, naming);
    text.replace(
        EXAMPLE_REPOSITORY,
        &format!("{REPOSITORY_PLACEHOLDER}/{}", naming.kebab),
    )
}

/// Prefix of the reference README paragraph replaced by the foundation identity.
const README_SOURCE_PREFIX: &str = "[CONSTITUTION.md]";

/// Prefix of the reference demonstration paragraph replaced during generation.
const README_DEMONSTRATION_PREFIX: &str = "The demonstration trusts";

fn rewrite_readme(destination: &Path, naming: &Naming, version: &str) -> Result<(), Error> {
    let path = destination.join("README.md");
    let text = fs::read_to_string(&path).map_err(|err| {
        error::tool(
            format!("cannot read {}: {err}", path.display()),
            "keep a root README.md in the reference workspace",
        )
    })?;
    let text = rewrite_readme_text(&text, naming, version)?;
    fs::write(&path, text).map_err(|err| {
        error::tool(
            format!("cannot write {}: {err}", path.display()),
            "check destination permissions",
        )
    })
}

/// Replace the reference identity paragraphs with the generated project's identity.
pub(super) fn rewrite_readme_text(
    text: &str,
    naming: &Naming,
    version: &str,
) -> Result<String, Error> {
    let heading = text
        .lines()
        .find(|line| line.starts_with("# "))
        .ok_or_else(|| error::policy("README.md has no level-one heading"))?;
    let text = text.replacen(heading, &format!("# {}", naming.kebab), 1);
    let source = text
        .lines()
        .find(|line| line.starts_with(README_SOURCE_PREFIX))
        .ok_or_else(|| error::policy("README.md has no reference identity paragraph"))?;
    let text = text.replacen(
        source,
        &format!(
            "Generated from the critical-systems Rust reference foundation, pinned to \
             [CONSTITUTION.md](./CONSTITUTION.md) v{version}."
        ),
        1,
    );
    let demonstration = text
        .lines()
        .find(|line| line.starts_with(README_DEMONSTRATION_PREFIX))
        .ok_or_else(|| error::policy("README.md has no reference demonstration paragraph"))?;
    Ok(text.replacen(
        demonstration,
        "Full §14.2 CI and Stage 3 assurance remain the adopter's responsibility.",
        1,
    ))
}

fn pinned_version(destination: &Path) -> Result<String, Error> {
    let law_path = destination.join("CONSTITUTION.md");
    let law = fs::read_to_string(&law_path).map_err(|err| {
        error::tool(
            format!("cannot read {}: {err}", law_path.display()),
            "materialize CONSTITUTION.md before rewriting the foundation identity",
        )
    })?;
    constitution_version(&law)
}

fn write_changelog(destination: &Path, version: &str) -> Result<(), Error> {
    let changelog = format!(
        "# Changelog\n\n## 0.1.0\n\n\
         - Generated by `cargo xtask new` from the critical-systems Rust reference foundation.\n\
         - Pinned constitution: v{version}.\n"
    );
    let path = destination.join("CHANGELOG.md");
    fs::write(&path, changelog).map_err(|err| {
        error::tool(
            format!("cannot write {}: {err}", path.display()),
            "check destination permissions",
        )
    })
}

/// Read the pinned law version from the copied constitution header.
fn constitution_version(law: &str) -> Result<String, Error> {
    const MARKER: &str = "**Version:**";
    law.lines()
        .take(10)
        .find_map(|line| line.split_once(MARKER).map(|(_head, tail)| tail))
        .and_then(|tail| tail.split_whitespace().next())
        .map(|token| token.trim_end_matches('·').to_owned())
        .filter(|token| !token.is_empty())
        .ok_or_else(|| error::policy("CONSTITUTION.md header has no pinned version"))
}
