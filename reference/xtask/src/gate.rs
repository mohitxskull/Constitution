//! Executable architecture gate (`[LINT-03]`) with live-needle self-tests.

use std::fs;
use std::path::Path;
use std::process::Command;

/// Allowed root entries under the closed-world anatomy (`[ARCH-06]`).
const ALLOWED_ROOT_ENTRIES: &[&str] = &[
    ".cargo",
    ".git",
    ".gitignore",
    "AGENTS.md",
    "CLAUDE.md",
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

/// Forbidden weasel/OOP tokens in file/directory names (`[NAM-01]`).
const BANNED_NAME_TOKENS: &[&str] = &[
    "util",
    "utils",
    "helper",
    "helpers",
    "common",
    "shared",
    "misc",
    "base",
    "manager",
    "handler",
    "processor",
    "service",
    "data",
    "info",
    "obj",
    "val",
    "tmp",
    "temp",
    "new2",
    "v2",
];

/// Run all static architecture checks against `root`.
///
/// # Errors
///
/// Returns a 3-part diagnostic string (`[RULE-ID] path — reason — remediation`) on violation.
pub fn run_all(root: &Path) -> Result<(), String> {
    check_closed_root(root)?;
    check_readme_budget(root)?;
    check_fixtures_manifest(root)?;
    check_tree_rules(root)?;
    check_dag_and_purity(root)?;
    Ok(())
}

/// Verify root contains only whitelisted entries and zero `docs/` directory (`[ARCH-06]`).
pub fn check_closed_root(root: &Path) -> Result<(), String> {
    let entries = fs::read_dir(root).map_err(|err| format!("[ARCH-06] read root failed: {err}"))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("[ARCH-06] dir entry error: {err}"))?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !ALLOWED_ROOT_ENTRIES.contains(&name_str.as_ref()) {
            return Err(format!(
                "[ARCH-06] unlisted root entry `{name_str}`; remove stray file/folder or move under an approved directory"
            ));
        }
    }
    Ok(())
}

/// Verify root `README.md` stays within 50 lines (`[BUD-01]`).
pub fn check_readme_budget(root: &Path) -> Result<(), String> {
    let path = root.join("README.md");
    let content =
        fs::read_to_string(&path).map_err(|err| format!("[ARCH-08] missing README.md: {err}"))?;
    let line_count = content.lines().count();
    if line_count > 50 {
        return Err(format!(
            "[BUD-01] README.md has {line_count} lines (> 50 ceiling); move prose into Rust `//!` headers"
        ));
    }
    Ok(())
}

/// Verify `fixtures/MANIFEST.sha256` using OS `sha256sum -c` without hand-rolling crypto (`[ARCH-06]`).
pub fn check_fixtures_manifest(root: &Path) -> Result<(), String> {
    let fixtures_dir = root.join("fixtures");
    if !fixtures_dir.exists() {
        return Ok(());
    }
    let status = Command::new("sha256sum")
        .current_dir(&fixtures_dir)
        .args(["-c", "--quiet", "MANIFEST.sha256"])
        .status()
        .map_err(|err| format!("[ARCH-06] failed to run sha256sum: {err}"))?;
    if !status.success() {
        return Err(String::from(
            "[ARCH-06] fixtures/MANIFEST.sha256 verification failed; regenerate hashes for modified fixtures",
        ));
    }
    Ok(())
}

/// Walk `crates/`, `bins/`, and `xtask/` verifying zero `mod.rs`, zero subcrate `.md`, single
/// `tests/it.rs`, weasel-word bans, directory caps, and forbidden source constructs.
pub fn check_tree_rules(root: &Path) -> Result<(), String> {
    for top in ["crates", "bins", "xtask"] {
        let dir = root.join(top);
        if dir.exists() {
            walk_dir(&dir, root)?;
        }
    }
    Ok(())
}

fn walk_dir(dir: &Path, root: &Path) -> Result<(), String> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir).map_err(|err| format!("read {}: {err}", dir.display()))? {
        entries.push(entry.map_err(|err| format!("entry {}: {err}", dir.display()))?);
    }
    let is_src_or_tests = dir
        .components()
        .any(|c| c.as_os_str() == "src" || c.as_os_str() == "tests");
    if is_src_or_tests && entries.len() > 12 {
        return Err(format!(
            "[MOD-04] `{}` has {} entries (> 12 cap); group cohesive submodules",
            dir.display(),
            entries.len()
        ));
    }
    if dir.file_name().is_some_and(|n| n == "tests")
        && dir.parent().is_some_and(|p| p.join("Cargo.toml").exists())
    {
        let rs_files = entries
            .iter()
            .filter(|e| e.path().extension().is_some_and(|ext| ext == "rs"))
            .count();
        if rs_files > 1 {
            return Err(format!(
                "[VER-01] `{}` has {rs_files} top-level tests/*.rs binaries (> 1 max); consolidate into tests/it.rs",
                dir.display()
            ));
        }
    }
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if path.is_dir() {
            check_banned_name(&path, &name_str)?;
            walk_dir(&path, root)?;
        } else {
            check_file_rules(&path, &name_str, root)?;
        }
    }
    Ok(())
}

fn check_banned_name(path: &Path, name: &str) -> Result<(), String> {
    let stem = name.strip_suffix(".rs").unwrap_or(name);
    for token in stem.split(['-', '_']) {
        if BANNED_NAME_TOKENS.contains(&token) {
            return Err(format!(
                "[NAM-01] `{}` contains banned token `{token}`; rename for domain meaning",
                path.display()
            ));
        }
    }
    Ok(())
}

fn check_file_rules(path: &Path, name: &str, root: &Path) -> Result<(), String> {
    if name == "mod.rs" {
        return Err(format!(
            "[MOD-01] `{}` is forbidden; use `x.rs` + `x/<child>.rs`",
            path.display()
        ));
    }
    if Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
    {
        return Err(format!(
            "[CHAR-04] `{}` is forbidden; move documentation into Rust `//!` headers",
            path.display()
        ));
    }
    if name == "build.rs" && path.starts_with(root.join("crates")) {
        return Err(format!(
            "[ARCH-06] `{}` is forbidden in library crates",
            path.display()
        ));
    }
    if !Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
    {
        return Ok(());
    }
    check_banned_name(path, name)?;
    let content =
        fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))?;
    check_rust_source(path, &content)
}

/// Inspect a single Rust file for SLOC ceilings and forbidden constructs (`[BUD-01]`, `[LINT-03]`).
pub fn check_rust_source(path: &Path, content: &str) -> Result<(), String> {
    let is_gate_file =
        path.ends_with("xtask/src/gate.rs") || path.ends_with("xtask/src/gate/tests.rs");
    let sloc = count_executable_sloc(content);
    let is_main = path.file_name().is_some_and(|n| n == "main.rs");
    let is_xtask = path.components().any(|c| c.as_os_str() == "xtask");
    if is_main && !is_xtask && sloc > 50 {
        return Err(format!(
            "[BUD-01] `{}` has {sloc} executable SLOC (> 50 main.rs ceiling)",
            path.display()
        ));
    }
    if sloc > 500 {
        return Err(format!(
            "[BUD-01] `{}` has {sloc} executable SLOC (> 500 file ceiling)",
            path.display()
        ));
    }
    if is_gate_file {
        return Ok(());
    }
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        let line_no = idx.saturating_add(1);
        if trimmed.contains("#[deprecated") {
            return Err(format!(
                "[EXT-02] {}:{line_no} `#[deprecated]` is forbidden; cut over cleanly",
                path.display()
            ));
        }
        if trimmed.contains("let _ =") {
            return Err(format!(
                "[ERR-03] {}:{line_no} silent `let _ =` discard is forbidden; handle explicitly",
                path.display()
            ));
        }
        if trimmed.contains("Ordering::Relaxed") {
            return Err(format!(
                "[MEM-07] {}:{line_no} `Ordering::Relaxed` is forbidden in control paths",
                path.display()
            ));
        }
    }
    Ok(())
}

/// Count executable non-comment, non-blank Rust lines (`[BUD-01]`).
#[must_use]
pub fn count_executable_sloc(content: &str) -> usize {
    content
        .lines()
        .filter(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty() && !trimmed.starts_with("//")
        })
        .count()
}

/// Verify diamond sibling isolation and `L0`/`xtask` empty `[dependencies]` (`[ARCH-01]`, `[ARCH-04]`).
pub fn check_dag_and_purity(root: &Path) -> Result<(), String> {
    check_empty_deps(&root.join("crates/demo-core/Cargo.toml"), "[ARCH-01]")?;
    check_empty_deps(&root.join("xtask/Cargo.toml"), "[ARCH-06]")?;
    let engine_toml = fs::read_to_string(root.join("crates/demo-engine-control/Cargo.toml"))
        .map_err(|err| format!("[ARCH-04] read engine Cargo.toml: {err}"))?;
    if engine_toml.contains("adapter-") {
        return Err(String::from(
            "[ARCH-04] L2b engine crate depends on L2a adapter crate; engines and adapters are strict siblings",
        ));
    }
    let adapter_toml = fs::read_to_string(root.join("crates/demo-adapter-memory/Cargo.toml"))
        .map_err(|err| format!("[ARCH-04] read adapter Cargo.toml: {err}"))?;
    if adapter_toml.contains("engine-") {
        return Err(String::from(
            "[ARCH-04] L2a adapter crate depends on L2b engine crate; adapters and engines are strict siblings",
        ));
    }
    let core_lib = fs::read_to_string(root.join("crates/demo-core/src/lib.rs"))
        .map_err(|err| format!("[ARCH-01] read core lib.rs: {err}"))?;
    if !core_lib.contains("#![cfg_attr(not(test), no_std)]") {
        return Err(String::from(
            "[ARCH-01] L0 core must declare `#![cfg_attr(not(test), no_std)]`",
        ));
    }
    Ok(())
}

fn check_empty_deps(cargo_toml: &Path, rule_id: &str) -> Result<(), String> {
    let content =
        fs::read_to_string(cargo_toml).map_err(|err| format!("{rule_id} read failed: {err}"))?;
    let mut in_deps = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_deps = trimmed == "[dependencies]";
            continue;
        }
        if in_deps && !trimmed.is_empty() && !trimmed.starts_with('#') {
            return Err(format!(
                "{rule_id} `{}` must have an empty `[dependencies]` table; found `{trimmed}`",
                cargo_toml.display()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
