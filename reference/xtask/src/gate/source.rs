//! Source-tree, naming, SLOC-budget, single-path, and forbidden-construct checks (`[MOD-01]`–`[LINT-03]`).
//!
//! The tree walk also owns the cross-file audits: lock hierarchy (`[MEM-12]`) and the
//! file/type naming grammar (`[NAM-03]`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use syn::visit::{self, Visit};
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
    check_lock_hierarchy(&files)?;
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
    check_module_root_name(path)?;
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

// ---------------------------------------------------------------------------
// Naming grammar (`[NAM-03]`).
//
// Mechanically checkable subset: a module root `x.rs` that owns `x/` names one
// module and is therefore singular (`tests.rs` is the [MOD-01] test roster), and
// type names spell acronyms in UpperCamelCase (`HsmKeyId`, never `HSMKeyId` or
// `HsmKeyID`) and never declare both a type and its naive plural in one file.
// Symmetry pairs, collection pluralization and unit suffixes on dimensional
// constants need meaning and stay review-owned ([LINT-05]).
// ---------------------------------------------------------------------------

/// A module root owning `x/` is singular; plural names belong to sibling-group directories.
pub(super) fn check_module_root_name(path: &Path) -> Result<(), Error> {
    let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
        return Ok(());
    };
    if stem == "tests" || !path.with_extension("").is_dir() {
        return Ok(());
    }
    let plural = stem.ends_with('s')
        && !["ss", "us", "is"]
            .iter()
            .any(|ending| stem.ends_with(ending));
    if plural {
        return Err(Error::gate(
            "NAM-03",
            format!(
                "`{}` owns a module directory but its name is plural",
                path.display()
            ),
            "name the module root singular; plural names belong to sibling-group directories",
        ));
    }
    Ok(())
}

/// Type declarations in one file, with the first declaration line.
#[derive(Default)]
struct TypeNames {
    types: BTreeMap<String, usize>,
}

impl TypeNames {
    fn record(&mut self, ident: &syn::Ident) {
        self.types
            .entry(ident.to_string())
            .or_insert_with(|| ident.span().start().line);
    }
}

impl<'ast> Visit<'ast> for TypeNames {
    fn visit_item_struct(&mut self, node: &'ast syn::ItemStruct) {
        self.record(&node.ident);
        visit::visit_item_struct(self, node);
    }

    fn visit_item_enum(&mut self, node: &'ast syn::ItemEnum) {
        self.record(&node.ident);
        visit::visit_item_enum(self, node);
    }

    fn visit_item_trait(&mut self, node: &'ast syn::ItemTrait) {
        self.record(&node.ident);
        visit::visit_item_trait(self, node);
    }

    fn visit_item_type(&mut self, node: &'ast syn::ItemType) {
        self.record(&node.ident);
        visit::visit_item_type(self, node);
    }
}

/// First all-capitals acronym run of two or more letters inside a type name.
fn acronym_run(name: &str) -> Option<String> {
    let mut run = String::new();
    for letter in name.chars().chain(std::iter::once(' ')) {
        if letter.is_uppercase() {
            run.push(letter);
        } else if run.chars().count() >= 2 {
            return Some(std::mem::take(&mut run));
        } else {
            run.clear();
        }
    }
    None
}

/// Enforce the type half of `[NAM-03]` on a parsed file.
pub(super) fn check_type_naming(path: &Path, file: &syn::File) -> Result<(), Error> {
    let mut names = TypeNames::default();
    names.visit_file(file);
    for (name, line) in &names.types {
        if let Some(acronym) = acronym_run(name) {
            return Err(Error::gate(
                "NAM-03",
                format!(
                    "{}:{line} type `{name}` spells acronym `{acronym}` in capitals",
                    path.display()
                ),
                "use UpperCamelCase acronyms (`HsmKeyId`, `CanFrame`)",
            ));
        }
    }
    for (name, line) in &names.types {
        if let Some(singular) = name.strip_suffix('s')
            && names.types.contains_key(singular)
        {
            return Err(Error::gate(
                "NAM-03",
                format!(
                    "{}:{line} type `{name}` duplicates singular `{singular}`",
                    path.display()
                ),
                "keep one singular type name; plural names are for collections",
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Lock hierarchy (`[MEM-12]`).
//
// `L2a` adapters and `L3` binaries may hold at most one lock without a
// documented hierarchy. With two or more lock declarations the owning crate
// root must carry `//! # Invariants` stating a total acquisition order. The
// check is syntactic: it counts `Mutex`/`RwLock` type occurrences, so a lock
// hidden behind a helper type or acquired only inside a dependency is
// invisible, and poisoning policy, cancel safety and the exercising test remain
// review-owned ([LINT-05]). The reference declares no lock in `L2a`/`L3`, so
// this check passes vacuously today; its needles prove it still fires.
// ---------------------------------------------------------------------------

/// Crate directory when `path` belongs to an `L2a` adapter or `L3` binary.
fn lock_scope(path: &Path) -> Option<PathBuf> {
    let parts: Vec<&std::ffi::OsStr> = path.iter().collect();
    for (index, part) in parts.iter().enumerate() {
        let Some(next) = parts.get(index.saturating_add(1)) else {
            break;
        };
        if part.to_str() == Some("crates")
            && next
                .to_str()
                .is_some_and(|name| name.starts_with("adapter-"))
        {
            return Some(
                parts
                    .iter()
                    .take(index.saturating_add(2))
                    .copied()
                    .collect(),
            );
        }
        if part.to_str() == Some("bins") {
            return Some(
                parts
                    .iter()
                    .take(index.saturating_add(2))
                    .copied()
                    .collect(),
            );
        }
    }
    None
}

/// Whether the crate root documents a total lock acquisition order under `# Invariants`.
fn documented_lock_order(scope: &Path) -> bool {
    let root = if scope
        .parent()
        .is_some_and(|parent| parent.ends_with("bins"))
    {
        scope.join("src/main.rs")
    } else {
        scope.join("src/lib.rs")
    };
    let Ok(text) = fs::read_to_string(root) else {
        return false;
    };
    let mut invariants = false;
    for line in text.lines() {
        let Some(doc) = line.trim_start().strip_prefix("//!") else {
            continue;
        };
        if doc.contains("# Invariants") {
            invariants = true;
        }
        if invariants && doc.to_lowercase().contains("acquisition order") {
            return true;
        }
    }
    false
}

/// Collect `Mutex`/`RwLock` type declarations per `L2a`/`L3` crate.
struct LockScan<'a> {
    path: &'a Path,
    found: Vec<(PathBuf, usize, String)>,
}

impl<'ast> Visit<'ast> for LockScan<'_> {
    fn visit_type_path(&mut self, node: &'ast syn::TypePath) {
        if let Some(segment) = node.path.segments.last() {
            let name = segment.ident.to_string();
            if name == "Mutex" || name == "RwLock" {
                self.found.push((
                    self.path.to_path_buf(),
                    segment.ident.span().start().line,
                    name,
                ));
            }
        }
        visit::visit_type_path(self, node);
    }
}

/// Reject more than one lock in an `L2a`/`L3` crate without a documented acquisition order.
pub(super) fn check_lock_hierarchy(files: &[PathBuf]) -> Result<(), Error> {
    let mut scopes: BTreeMap<PathBuf, Vec<(PathBuf, usize, String)>> = BTreeMap::new();
    for path in files {
        let Some(scope) = lock_scope(path) else {
            continue;
        };
        let source = fs::read_to_string(path).map_err(|err| {
            Error::gate(
                "LINT-03",
                format!("read {}: {err}", path.display()),
                "check file encoding",
            )
        })?;
        let file = syn::parse_file(&source).map_err(|err| {
            Error::gate(
                "LINT-03",
                format!("{}:{} {err}", path.display(), err.span().start().line),
                "fix Rust syntax before the lock audit",
            )
        })?;
        let mut scan = LockScan {
            path,
            found: Vec::new(),
        };
        scan.visit_file(&file);
        scopes.entry(scope).or_default().extend(scan.found);
    }
    for (scope, sites) in scopes {
        if sites.len() <= 1 || documented_lock_order(&scope) {
            continue;
        }
        if let Some((path, line, lock)) = sites.first() {
            return Err(Error::gate(
                "MEM-12",
                format!(
                    "{}:{} `{lock}` is one of {} lock declarations in `{}` with no documented acquisition order",
                    path.display(),
                    line,
                    sites.len(),
                    scope.display()
                ),
                "state the total lock acquisition order in `//! # Invariants` of the crate root",
            ));
        }
    }
    Ok(())
}
