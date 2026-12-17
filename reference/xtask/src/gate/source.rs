//! Source-tree, naming, SLOC-budget, single-path, and forbidden-construct checks (`[MOD-01]`–`[LINT-03]`).

use std::fs;
use std::path::Path;

use syn::{Attribute, Meta, Token, punctuated::Punctuated};

use crate::error::Error;

/// Forbidden weasel/OOP tokens in file, directory and identifier names (`[NAM-01]`).
pub(crate) const BANNED_NAME_TOKENS: &[&str] = &[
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
    let mut files = Vec::new();
    for top in ["crates", "bins", "xtask"] {
        let dir = root.join(top);
        if dir.exists() {
            walk_dir(&dir, root, &mut files)?;
        }
    }
    super::traceability::check(&files)?;
    super::checks::check_constants(root, &files)?;
    super::budget::check(root, &files)
}

fn walk_dir(dir: &Path, root: &Path, files: &mut Vec<std::path::PathBuf>) -> Result<(), Error> {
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
            walk_dir(&path, root, files)?;
        } else {
            check_file_rules(&path, &name_str, root)?;
            if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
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
    if let Some(token) = banned_token(stem) {
        return Err(Error::gate(
            "NAM-01",
            format!("`{}` contains banned token `{token}`", path.display()),
            "rename for exact domain invariant or physical role",
        ));
    }
    Ok(())
}

/// True when `current` starts a new camel-case word after `previous`.
fn is_word_boundary(previous: char, current: char, next_is_lower: bool) -> bool {
    current.is_uppercase()
        && (previous.is_lowercase()
            || previous.is_ascii_digit()
            || (previous.is_uppercase() && next_is_lower))
}

/// Split `name` into lowercase words at `_`/`-` and camel-case boundaries.
pub(super) fn name_words(name: &str) -> Vec<String> {
    let mut words = Vec::new();
    for part in name.split(['_', '-']) {
        let letters: Vec<char> = part.chars().collect();
        let mut word = String::new();
        let mut previous: Option<char> = None;
        for (index, current) in letters.iter().copied().enumerate() {
            let next_is_lower = letters
                .get(index.saturating_add(1))
                .is_some_and(|next| next.is_lowercase());
            if let Some(before) = previous
                && is_word_boundary(before, current, next_is_lower)
            {
                words.push(word.to_lowercase());
                word = String::new();
            }
            word.push(current);
            previous = Some(current);
        }
        if !word.is_empty() {
            words.push(word.to_lowercase());
        }
    }
    words
}

/// First banned weasel token inside `name`, if any (`[NAM-01]`).
pub(super) fn banned_token(name: &str) -> Option<&'static str> {
    name_words(name).into_iter().find_map(|word| {
        BANNED_NAME_TOKENS
            .iter()
            .copied()
            .find(|banned| *banned == word)
    })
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

/// Inspect a single Rust file for inline budgets, public paths and forbidden syntax.
pub fn check_rust_source(path: &Path, content: &str) -> Result<(), Error> {
    super::syntax::check(path, content)
}

/// Three-valued truth of a `cfg` predicate with `test` fixed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Truth {
    /// True for every assignment of the remaining `cfg` atoms.
    Always,
    /// Depends on atoms that are unknown at gate time.
    Maybe,
    /// False for every assignment of the remaining `cfg` atoms.
    Never,
}

/// Whether `attr` is a `#[cfg(...)]` predicate that mentions `test` and can enable under it.
///
/// `test`, `all(test, unix)` and `any(test, unix)` enable; `not(test)` cannot; predicates
/// that never mention `test` (`unix`, `feature = "sim"`) are not test modules.
pub(super) fn enables_test(attr: &Attribute) -> bool {
    if !attr.path().is_ident("cfg") {
        return false;
    }
    let Ok(predicate) = attr.parse_args::<Meta>() else {
        return false;
    };
    mentions_test(&predicate) && evaluate(&predicate, Truth::Always) != Truth::Never
}

fn mentions_test(meta: &Meta) -> bool {
    meta.path().is_ident("test") || nested(meta).iter().any(mentions_test)
}

fn evaluate(meta: &Meta, test: Truth) -> Truth {
    if meta.path().is_ident("test") {
        return test;
    }
    if meta.path().is_ident("all") {
        return nested(meta).iter().fold(Truth::Always, |truth, item| {
            and(truth, evaluate(item, test))
        });
    }
    if meta.path().is_ident("any") {
        return nested(meta)
            .iter()
            .fold(Truth::Never, |truth, item| or(truth, evaluate(item, test)));
    }
    if meta.path().is_ident("not") {
        return match nested(meta).first() {
            Some(inner) => negate(evaluate(inner, test)),
            None => Truth::Maybe,
        };
    }
    // Feature flags, target cfgs and `key = "value"` pairs are unknown at gate time.
    Truth::Maybe
}

fn nested(meta: &Meta) -> Vec<Meta> {
    let Meta::List(list) = meta else {
        return Vec::new();
    };
    list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        .map_or_else(|_| Vec::new(), |items| items.into_iter().collect())
}

fn and(left: Truth, right: Truth) -> Truth {
    match (left, right) {
        (Truth::Never, _) | (_, Truth::Never) => Truth::Never,
        (Truth::Always, Truth::Always) => Truth::Always,
        _ => Truth::Maybe,
    }
}

fn or(left: Truth, right: Truth) -> Truth {
    match (left, right) {
        (Truth::Always, _) | (_, Truth::Always) => Truth::Always,
        (Truth::Never, Truth::Never) => Truth::Never,
        _ => Truth::Maybe,
    }
}

fn negate(truth: Truth) -> Truth {
    match truth {
        Truth::Always => Truth::Never,
        Truth::Maybe => Truth::Maybe,
        Truth::Never => Truth::Always,
    }
}
