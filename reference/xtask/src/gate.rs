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
    check_dag_and_manifests(root)?;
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

/// Walk `crates/`, `bins/`, and `xtask/` enforcing tree, depth, naming, and source rules.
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
    check_dir_limits(dir, &entries)?;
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

fn check_dir_limits(dir: &Path, entries: &[fs::DirEntry]) -> Result<(), String> {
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
    if let Some(depth) = src_nesting_depth(dir)
        && depth > 3
    {
        return Err(format!(
            "[MOD-03] `{}` has src nesting depth {depth} (> 3 max); flatten or split crate",
            dir.display()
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
    Ok(())
}

fn src_nesting_depth(dir: &Path) -> Option<usize> {
    let mut depth = 0_usize;
    let mut found_src = false;
    for comp in dir.components() {
        if found_src {
            depth = depth.saturating_add(1);
        } else if comp.as_os_str() == "src" {
            found_src = true;
        }
    }
    found_src.then_some(depth)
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

/// Inspect a single Rust file for SLOC ceilings, single public path, and forbidden constructs.
pub fn check_rust_source(path: &Path, content: &str) -> Result<(), String> {
    let is_gate_file =
        path.ends_with("xtask/src/gate.rs") || path.ends_with("xtask/src/gate/tests.rs");
    check_sloc_ceilings(path, content)?;
    if is_gate_file {
        return Ok(());
    }
    check_single_public_path(path, content)?;
    check_forbidden_lines(path, content)?;
    Ok(())
}

fn check_sloc_ceilings(path: &Path, content: &str) -> Result<(), String> {
    let sloc = count_executable_sloc(content);
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let is_xtask = path.components().any(|c| c.as_os_str() == "xtask");
    if file_name == "main.rs" && !is_xtask && sloc > 50 {
        return Err(format!(
            "[BUD-01] `{}` has {sloc} executable SLOC (> 50 main.rs ceiling)",
            path.display()
        ));
    }
    if file_name == "lib.rs" && sloc > 100 {
        return Err(format!(
            "[MOD-02] `{}` has {sloc} executable SLOC (> 100 lib.rs root ceiling)",
            path.display()
        ));
    }
    if sloc > 500 {
        return Err(format!(
            "[BUD-01] `{}` has {sloc} executable SLOC (> 500 file ceiling)",
            path.display()
        ));
    }
    Ok(())
}

fn check_single_public_path(path: &Path, content: &str) -> Result<(), String> {
    let mut pub_mods: Vec<&str> = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("pub mod ")
            && let Some(mod_name) = rest.strip_suffix(';')
        {
            if mod_name == "prelude" {
                return Err(format!(
                    "[MOD-06] `{}` defines forbidden `pub mod prelude`",
                    path.display()
                ));
            }
            pub_mods.push(mod_name);
        }
        if trimmed.starts_with("pub use ") && trimmed.contains("::*") {
            return Err(format!(
                "[MOD-06] `{}` contains forbidden glob re-export `{trimmed}`",
                path.display()
            ));
        }
    }
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("pub use ") {
            for &m in &pub_mods {
                if rest.starts_with(&format!("{m}::")) {
                    return Err(format!(
                        "[MOD-06] `{}` exposes `{m}` via both `pub mod {m}` and `pub use {m}::...`; use `pub(crate) mod {m}`",
                        path.display()
                    ));
                }
            }
        }
    }
    Ok(())
}

fn check_forbidden_lines(path: &Path, content: &str) -> Result<(), String> {
    let path_str = path.to_string_lossy();
    let is_core_or_engine =
        path_str.contains("crates/core/") || path_str.contains("crates/engine-");
    let is_bin = path_str.contains("bins/");
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        let line_no = idx.saturating_add(1);
        check_global_line_bans(path, trimmed, line_no)?;
        if is_core_or_engine && (trimmed.contains("HashMap") || trimmed.contains("HashSet")) {
            return Err(format!(
                "[SAFE-04] {}:{line_no} unordered HashMap/HashSet is forbidden in core/engines",
                path.display()
            ));
        }
        if is_core_or_engine
            && (trimmed.contains("Arc<Mutex")
                || trimmed.contains("Arc<RwLock")
                || trimmed.contains("unbounded_channel"))
        {
            return Err(format!(
                "[MEM-04] {}:{line_no} Arc<Mutex>/unbounded_channel is forbidden in core/engines",
                path.display()
            ));
        }
        if !is_bin && trimmed.contains("std::env::var") {
            return Err(format!(
                "[MOD-07] {}:{line_no} `std::env::var` is forbidden outside `bins/*`",
                path.display()
            ));
        }
    }
    Ok(())
}

fn check_global_line_bans(path: &Path, trimmed: &str, line_no: usize) -> Result<(), String> {
    let checks: &[(&str, &str, &str)] = &[
        (
            "#[deprecated",
            "[EXT-02]",
            "`#[deprecated]` is forbidden; cut over cleanly",
        ),
        (
            "#[non_exhaustive]",
            "[SAFE-09]",
            "`#[non_exhaustive]` is forbidden on internal workspace enums",
        ),
        (
            "let _ =",
            "[ERR-03]",
            "silent `let _ =` discard is forbidden; handle explicitly",
        ),
        (
            "Ordering::Relaxed",
            "[MEM-07]",
            "`Ordering::Relaxed` is forbidden in control paths",
        ),
        (
            "\"sh\", \"-c\"",
            "[SEC-04]",
            "shell interpolation `sh -c` is forbidden",
        ),
    ];
    for &(needle, rule, reason) in checks {
        if trimmed.contains(needle) {
            return Err(format!("{rule} {}:{line_no} {reason}", path.display()));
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

/// Dynamically verify DAG sibling isolation, `L0`/`xtask` empty deps, and crate `description` metadata.
pub fn check_dag_and_manifests(root: &Path) -> Result<(), String> {
    check_empty_deps(&root.join("crates/core/Cargo.toml"), "[ARCH-01]")?;
    check_empty_deps(&root.join("xtask/Cargo.toml"), "[ARCH-06]")?;
    check_member_manifest(&root.join("xtask/Cargo.toml"))?;
    let core_lib = fs::read_to_string(root.join("crates/core/src/lib.rs"))
        .map_err(|err| format!("[ARCH-01] read core lib.rs: {err}"))?;
    if !core_lib.contains("#![cfg_attr(not(test), no_std)]") {
        return Err(String::from(
            "[ARCH-01] L0 core must declare `#![cfg_attr(not(test), no_std)]`",
        ));
    }
    check_crates_dir_manifests(&root.join("crates"))?;
    check_bins_dir_manifests(&root.join("bins"))?;
    Ok(())
}

fn check_crates_dir_manifests(crates_dir: &Path) -> Result<(), String> {
    for entry in fs::read_dir(crates_dir).map_err(|err| format!("read crates/: {err}"))? {
        let entry = entry.map_err(|err| format!("crates/ entry: {err}"))?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let manifest = path.join("Cargo.toml");
        let content = check_member_manifest(&manifest)?;
        let dir_name = entry.file_name();
        let name = dir_name.to_string_lossy();
        if name.starts_with("engine-") && content.contains("adapter-") {
            return Err(format!(
                "[ARCH-04] `{}` depends on an adapter crate; engines and adapters are strict siblings",
                manifest.display()
            ));
        }
        if name.starts_with("adapter-") && content.contains("engine-") {
            return Err(format!(
                "[ARCH-04] `{}` depends on an engine crate; adapters and engines are strict siblings",
                manifest.display()
            ));
        }
    }
    Ok(())
}

fn check_bins_dir_manifests(bins_dir: &Path) -> Result<(), String> {
    if !bins_dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(bins_dir).map_err(|err| format!("read bins/: {err}"))? {
        let entry = entry.map_err(|err| format!("bins/ entry: {err}"))?;
        let path = entry.path();
        if path.is_dir() {
            let _content = check_member_manifest(&path.join("Cargo.toml"))?;
        }
    }
    Ok(())
}

/// Verify a member `Cargo.toml` defines `description = "..."` and `readme.workspace = true` (`[ARCH-08]`).
pub fn check_member_manifest(manifest: &Path) -> Result<String, String> {
    let content = fs::read_to_string(manifest)
        .map_err(|err| format!("[ARCH-08] read {}: {err}", manifest.display()))?;
    let has_desc = content
        .lines()
        .any(|l| l.trim().starts_with("description = \"") && l.trim().len() > 16);
    if !has_desc {
        return Err(format!(
            "[ARCH-08] `{}` is missing a non-empty `description = \"...\"` in `[package]`",
            manifest.display()
        ));
    }
    if !content.contains("readme = false") {
        return Err(format!(
            "[ARCH-08] `{}` must set `readme = false` (subcrate README.md files are forbidden)",
            manifest.display()
        ));
    }
    Ok(content)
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
