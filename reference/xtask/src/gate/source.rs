//! Source-tree, naming, SLOC-budget, single-path, and forbidden-construct checks (`[MOD-01]`–`[LINT-03]`).

use std::fs;
use std::path::Path;

use crate::error::Error;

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

/// Walk `crates/`, `bins/`, and `xtask/` enforcing tree, depth, naming, and source rules.
pub fn check_tree_rules(root: &Path) -> Result<(), Error> {
    for top in ["crates", "bins", "xtask"] {
        let dir = root.join(top);
        if dir.exists() {
            walk_dir(&dir, root)?;
        }
    }
    Ok(())
}

fn walk_dir(dir: &Path, root: &Path) -> Result<(), Error> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir).map_err(|err| {
        Error::gate(
            "MOD-04",
            format!("read {}: {err}", dir.display()),
            "check directory",
        )
    })? {
        entries.push(entry.map_err(|err| {
            Error::gate(
                "MOD-04",
                format!("entry {}: {err}", dir.display()),
                "check permissions",
            )
        })?);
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

fn check_dir_limits(dir: &Path, entries: &[fs::DirEntry]) -> Result<(), Error> {
    let is_src_or_tests = dir
        .components()
        .any(|comp| comp.as_os_str() == "src" || comp.as_os_str() == "tests");
    if is_src_or_tests && entries.len() > 12 {
        return Err(Error::gate(
            "MOD-04",
            format!(
                "`{}` has {} entries (> 12 cap)",
                dir.display(),
                entries.len()
            ),
            "group cohesive submodules into subdirectories",
        ));
    }
    if let Some(depth) = src_nesting_depth(dir)
        && depth > 3
    {
        return Err(Error::gate(
            "MOD-03",
            format!(
                "`{}` has src nesting depth {depth} (> 3 max)",
                dir.display()
            ),
            "flatten modules or split crate",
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
            return Err(Error::gate(
                "VER-01",
                format!(
                    "`{}` has {rs_files} top-level tests/*.rs binaries (> 1 max)",
                    dir.display()
                ),
                "consolidate integration tests into one `tests/it.rs` binary",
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

fn check_banned_name(path: &Path, name: &str) -> Result<(), Error> {
    let stem = name.strip_suffix(".rs").unwrap_or(name);
    for token in stem.split(['-', '_']) {
        if BANNED_NAME_TOKENS.contains(&token) {
            return Err(Error::gate(
                "NAM-01",
                format!("`{}` contains banned token `{token}`", path.display()),
                "rename for exact domain invariant or physical role",
            ));
        }
    }
    Ok(())
}

fn check_file_rules(path: &Path, name: &str, root: &Path) -> Result<(), Error> {
    if name == "mod.rs" {
        return Err(Error::gate(
            "MOD-01",
            format!("`{}` is forbidden", path.display()),
            "use `x.rs` + `x/<child>.rs` instead of `mod.rs`",
        ));
    }
    if name == "tests.rs" && path.parent().is_some_and(|p| p.ends_with("src")) {
        return Err(Error::gate(
            "MOD-01",
            format!("standalone `{}` at crate root is forbidden", path.display()),
            "colocate unit tests in `src/<module>/tests.rs` or `tests/it.rs`",
        ));
    }
    if name.ends_with(".proptest-regressions") {
        return Err(Error::gate(
            "VER-04",
            format!("`{}` is forbidden", path.display()),
            "disable proptest failure_persistence and commit named regression tests",
        ));
    }
    if Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
    {
        return Err(Error::gate(
            "CHAR-04",
            format!("`{}` is forbidden", path.display()),
            "move documentation into Rust `//!` headers",
        ));
    }
    if name == "build.rs" && path.starts_with(root.join("crates")) {
        return Err(Error::gate(
            "ARCH-06",
            format!("`{}` is forbidden in library crates", path.display()),
            "remove build.rs from library crates",
        ));
    }
    if !Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
    {
        return Ok(());
    }
    check_banned_name(path, name)?;
    let content = fs::read_to_string(path).map_err(|err| {
        Error::gate(
            "LINT-03",
            format!("read {}: {err}", path.display()),
            "check file encoding",
        )
    })?;
    check_rust_source(path, &content)
}

/// Inspect a single Rust file for SLOC ceilings, single public path, and forbidden constructs.
pub fn check_rust_source(path: &Path, content: &str) -> Result<(), Error> {
    check_sloc_ceilings(path, content)?;
    check_single_public_path(path, content)?;
    let is_needle_table_file =
        path.ends_with("xtask/src/gate/source.rs") || path.ends_with("xtask/src/gate/tests.rs");
    if !is_needle_table_file {
        check_forbidden_lines(path, content)?;
    }
    Ok(())
}

fn check_sloc_ceilings(path: &Path, content: &str) -> Result<(), Error> {
    let sloc = count_executable_sloc(content);
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let is_xtask = path.components().any(|c| c.as_os_str() == "xtask");
    let is_dedicated_test =
        file_name == "tests.rs" || path.components().any(|c| c.as_os_str() == "tests");

    if file_name == "main.rs" && !is_xtask && sloc > 50 {
        return Err(Error::gate(
            "BUD-01",
            format!(
                "`{}` has {sloc} executable SLOC (> 50 main.rs ceiling)",
                path.display()
            ),
            "keep binary main.rs <= 50 executable SLOC",
        ));
    }
    if file_name == "lib.rs" && sloc > 100 {
        return Err(Error::gate(
            "MOD-02",
            format!(
                "`{}` has {sloc} executable SLOC (> 100 lib.rs root ceiling)",
                path.display()
            ),
            "keep lib.rs thin (docs, mod declarations, and facade re-exports)",
        ));
    }
    let ceiling = if is_dedicated_test { 800 } else { 500 };
    if sloc > ceiling {
        return Err(Error::gate(
            "BUD-01",
            format!(
                "`{}` has {sloc} executable SLOC (> {ceiling} ceiling)",
                path.display()
            ),
            "split file into cohesive submodules",
        ));
    }
    if !is_dedicated_test {
        let inline_test_sloc = count_inline_test_sloc(content);
        if inline_test_sloc > 150 {
            return Err(Error::gate(
                "BUD-01",
                format!(
                    "`{}` has {inline_test_sloc} inline #[cfg(test)] SLOC (> 150 ceiling)",
                    path.display()
                ),
                "move unit tests into `src/<module>/tests.rs`",
            ));
        }
    }
    Ok(())
}

fn check_single_public_path(path: &Path, content: &str) -> Result<(), Error> {
    let mut pub_mods: Vec<&str> = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("pub mod ")
            && let Some(mod_name) = rest.strip_suffix(';')
        {
            if mod_name == "prelude" {
                return Err(Error::gate(
                    "MOD-06",
                    format!("`{}` defines forbidden `pub mod prelude`", path.display()),
                    "export public items explicitly at crate root",
                ));
            }
            pub_mods.push(mod_name);
        }
        if trimmed.starts_with("pub use ") && trimmed.contains("::*") {
            return Err(Error::gate(
                "MOD-06",
                format!(
                    "`{}` contains forbidden glob re-export `{trimmed}`",
                    path.display()
                ),
                "replace glob re-export with explicit `#[doc(inline)] pub use`",
            ));
        }
    }
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("pub use ") {
            for &module in &pub_mods {
                if rest.starts_with(&format!("{module}::")) {
                    return Err(Error::gate(
                        "MOD-06",
                        format!(
                            "`{}` exposes `{module}` via both `pub mod` and `pub use`",
                            path.display()
                        ),
                        format!("change `pub mod {module};` to `pub(crate) mod {module};`"),
                    ));
                }
            }
        }
    }
    Ok(())
}

fn check_forbidden_lines(path: &Path, content: &str) -> Result<(), Error> {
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
            return Err(Error::gate(
                "SAFE-04",
                format!(
                    "{}:{line_no} unordered HashMap/HashSet is forbidden",
                    path.display()
                ),
                "use FixedArena, BTreeMap, or BTreeSet",
            ));
        }
        if is_core_or_engine
            && (trimmed.contains("impl core::ops::Add")
                || trimmed.contains("impl core::ops::Sub")
                || trimmed.contains("impl core::ops::Mul")
                || trimmed.contains("impl core::ops::Div")
                || trimmed.contains("impl core::ops::Rem"))
        {
            return Err(Error::gate(
                "NUM-01",
                format!(
                    "{}:{line_no} arithmetic operator overloading is forbidden on domain quantities",
                    path.display()
                ),
                "expose named checked methods (`try_add`, `checked_mul_ratio`)",
            ));
        }
        if is_core_or_engine
            && (trimmed.contains("Arc<Mutex")
                || trimmed.contains("Arc<RwLock")
                || trimmed.contains("unbounded_channel"))
        {
            return Err(Error::gate(
                "MEM-04",
                format!(
                    "{}:{line_no} Arc<Mutex>/unbounded_channel is forbidden in core/engines",
                    path.display()
                ),
                "use single-owner engine loops fed via bounded channels",
            ));
        }
        if !is_bin && trimmed.contains("std::env::var") {
            return Err(Error::gate(
                "MOD-07",
                format!(
                    "{}:{line_no} `std::env::var` is forbidden outside `bins/*`",
                    path.display()
                ),
                "parse environment config once in `bins/*/src/config.rs`",
            ));
        }
    }
    Ok(())
}

fn check_global_line_bans(path: &Path, trimmed: &str, line_no: usize) -> Result<(), Error> {
    let checks: &[(&str, &'static str, &str, &str)] = &[
        (
            "#[deprecated",
            "EXT-02",
            "`#[deprecated]` is forbidden",
            "cut over atomically in one commit",
        ),
        (
            "#[non_exhaustive]",
            "SAFE-09",
            "`#[non_exhaustive]` is forbidden on internal workspace enums",
            "keep internal enums closed for exhaustive matching",
        ),
        (
            "#[expect(dead_code",
            "LINT-02",
            "`#[expect(dead_code)]` is forbidden",
            "delete unused code instead of suppressing dead_code",
        ),
        (
            "let _ =",
            "ERR-03",
            "silent `let _ =` discard is forbidden",
            "handle Result explicitly or call a counting drop handler",
        ),
        (
            ".ok()",
            "ERR-03",
            "silent `.ok()` discard is forbidden",
            "match Result explicitly or propagate with `?`",
        ),
        (
            ".unwrap_or_default()",
            "ERR-03",
            "silent `.unwrap_or_default()` discard is forbidden",
            "match Result/Option explicitly",
        ),
        (
            "Ordering::Relaxed",
            "MEM-07",
            "`Ordering::Relaxed` is forbidden in control paths",
            "use SeqCst or documented Acquire/Release pairs",
        ),
        (
            "\"sh\", \"-c\"",
            "SEC-04",
            "shell interpolation `sh -c` is forbidden",
            "spawn binaries directly via Command::new(bin).args([...])",
        ),
    ];
    for &(needle, rule, reason, remediation) in checks {
        if trimmed.contains(needle) {
            return Err(Error::gate(
                rule,
                format!("{}:{line_no} {reason}", path.display()),
                remediation,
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

fn count_inline_test_sloc(content: &str) -> usize {
    let mut in_test_mod = false;
    let mut count = 0_usize;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == "#[cfg(test)]" {
            in_test_mod = true;
        }
        if in_test_mod && !trimmed.is_empty() && !trimmed.starts_with("//") {
            count = count.saturating_add(1);
        }
    }
    count
}
