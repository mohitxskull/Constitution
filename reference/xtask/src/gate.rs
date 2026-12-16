//! Executable architecture gate coordinator (`[LINT-03]`) with live-needle self-tests.

pub(crate) mod manifest;
pub(crate) mod source;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::error::Error;

/// Allowed root entries under the closed-world anatomy (`[ARCH-06]`).
const ALLOWED_ROOT_ENTRIES: &[&str] = &[
    ".cargo",
    ".git",
    ".gitignore",
    "AGENTS.md",
    "CONSTITUTION.md",
    "Cargo.lock",
    "Cargo.toml",
    "README.md",
    "benches",
    "bins",
    "clippy.toml",
    "crates",
    "deny.toml",
    "deploy",
    "fixtures",
    "fuzz",
    "rust-toolchain.toml",
    "rustfmt.toml",
    "target",
    "vendor",
    "xtask",
];

/// Run all static architecture checks against `root`.
///
/// # Errors
///
/// Returns a typed 3-part [`Error`] on the first constitutional violation.
pub fn run_all(root: &Path, pinned_version: &str) -> Result<(), Error> {
    check_closed_root(root)?;
    check_constitution_version(root, pinned_version)?;
    check_agents_pointer(root)?;
    check_readme_budget(root)?;
    check_fixtures_manifest(root)?;
    source::check_tree_rules(root)?;
    manifest::check_dag_and_manifests(root)?;
    Ok(())
}

/// Verify root contains only whitelisted entries and zero `docs/` directory (`[ARCH-06]`).
pub fn check_closed_root(root: &Path) -> Result<(), Error> {
    let entries = fs::read_dir(root).map_err(|err| {
        Error::gate(
            "ARCH-06",
            format!("read root failed: {err}"),
            "check root path",
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|err| {
            Error::gate(
                "ARCH-06",
                format!("dir entry error: {err}"),
                "check root permissions",
            )
        })?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !ALLOWED_ROOT_ENTRIES.contains(&name_str.as_ref()) {
            return Err(Error::gate(
                "ARCH-06",
                format!("unlisted root entry `{name_str}`"),
                "remove stray file/folder or move under an approved §1.2 directory",
            ));
        }
    }
    Ok(())
}

/// Verify `CONSTITUTION.md` header version matches `xtask`'s pinned version (`[CHAR-03]`).
pub fn check_constitution_version(root: &Path, pinned_version: &str) -> Result<(), Error> {
    let path = root.join("CONSTITUTION.md");
    let content = fs::read_to_string(&path).map_err(|err| {
        Error::gate(
            "CHAR-03",
            format!("missing CONSTITUTION.md: {err}"),
            "copy CONSTITUTION.md to repository root",
        )
    })?;
    let expected = format!("**Version:** {pinned_version} ");
    if !content
        .lines()
        .take(10)
        .any(|line| line.contains(&expected))
    {
        return Err(Error::gate(
            "CHAR-03",
            format!("CONSTITUTION.md version does not match xtask pin `{pinned_version}`"),
            "update CONSTITUTION_VERSION in xtask/src/main.rs to match CONSTITUTION.md",
        ));
    }
    Ok(())
}

/// Verify `AGENTS.md` stays minimal (`<= 5` lines) and points to `CONSTITUTION.md` (`[ARCH-08]`).
pub fn check_agents_pointer(root: &Path) -> Result<(), Error> {
    let path = root.join("AGENTS.md");
    let content = fs::read_to_string(&path).map_err(|err| {
        Error::gate(
            "ARCH-08",
            format!("missing AGENTS.md: {err}"),
            "create a 3-line AGENTS.md pointing to CONSTITUTION.md",
        )
    })?;
    let line_count = content.lines().count();
    if line_count > 5 || !content.contains("CONSTITUTION.md") {
        return Err(Error::gate(
            "ARCH-08",
            format!(
                "AGENTS.md must be <= 5 lines and reference CONSTITUTION.md (found {line_count} lines)"
            ),
            "keep AGENTS.md as a 3-line binding pointer to CONSTITUTION.md",
        ));
    }
    Ok(())
}

/// Verify root `README.md` stays within 50 lines (`[BUD-01]`).
pub fn check_readme_budget(root: &Path) -> Result<(), Error> {
    let path = root.join("README.md");
    let content = fs::read_to_string(&path).map_err(|err| {
        Error::gate(
            "ARCH-08",
            format!("missing README.md: {err}"),
            "create concise root README.md",
        )
    })?;
    let line_count = content.lines().count();
    if line_count > 50 {
        return Err(Error::gate(
            "BUD-01",
            format!("README.md has {line_count} lines (> 50 ceiling)"),
            "move prose into Rust `//!` headers",
        ));
    }
    Ok(())
}

/// Verify every file in `fixtures/` is tracked in `MANIFEST.sha256` and passes `sha256sum -c` (`[ARCH-06]`, `[MOD-07]`).
pub fn check_fixtures_manifest(root: &Path) -> Result<(), Error> {
    let fixtures_dir = root.join("fixtures");
    if !fixtures_dir.exists() {
        return Ok(());
    }
    let manifest_path = fixtures_dir.join("MANIFEST.sha256");
    let manifest_content = fs::read_to_string(&manifest_path).map_err(|err| {
        Error::gate(
            "MOD-07",
            format!("missing fixtures/MANIFEST.sha256: {err}"),
            "generate SHA-256 manifest for all fixture files",
        )
    })?;
    let mut tracked = BTreeSet::new();
    for line in manifest_content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((_, filename)) = trimmed.split_once("  ") {
            tracked.insert(filename.trim().to_owned());
        }
    }
    for entry in fs::read_dir(&fixtures_dir).map_err(|err| {
        Error::gate(
            "MOD-07",
            format!("read fixtures/ failed: {err}"),
            "check fixtures directory",
        )
    })? {
        let entry = entry.map_err(|err| {
            Error::gate(
                "MOD-07",
                format!("fixtures/ entry error: {err}"),
                "check fixtures permissions",
            )
        })?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != "MANIFEST.sha256" && !tracked.contains(&name) {
            return Err(Error::gate(
                "MOD-07",
                format!("untracked fixture file `fixtures/{name}` is missing from MANIFEST.sha256"),
                "add its SHA-256 digest to fixtures/MANIFEST.sha256 or remove the stray file",
            ));
        }
    }
    let status = Command::new("sha256sum")
        .current_dir(&fixtures_dir)
        .args(["-c", "--quiet", "MANIFEST.sha256"])
        .status()
        .map_err(|err| {
            Error::gate(
                "ARCH-06",
                format!("failed to run sha256sum: {err}"),
                "install coreutils sha256sum",
            )
        })?;
    if !status.success() {
        return Err(Error::gate(
            "ARCH-06",
            "fixtures/MANIFEST.sha256 verification failed",
            "regenerate hashes for intentionally modified fixtures",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
