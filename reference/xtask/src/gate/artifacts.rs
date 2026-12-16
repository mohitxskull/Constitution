//! Native-language artifact placement and loading inventory (`[MOD-08]`).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use syn::visit::{self, Visit};
use syn::{Expr, Lit, Macro};

use crate::error::Error;

/// Extensions recognised as foreign-language program text. Shell scripts are excluded:
/// process invocation is governed by `[SEC-04]`.
const NATIVE_EXTENSIONS: &[&str] = &["sql", "json", "toml"];

/// Maximum bytes for one native artifact (`[MOD-08]`).
const ARTIFACT_BYTES_MAX: u64 = 1_048_576;
/// Maximum bytes for one artifact directory (`[MOD-08]`).
const ARTIFACT_DIR_BYTES_MAX: u64 = 4_194_304;

fn violation(path: &Path, detail: &str) -> Error {
    Error::gate(
        "MOD-08",
        format!("{}: {detail}", path.display()),
        "place native artifacts in the owning crate's migrations/, sql/ or resources/ and load them with include_str!/include_bytes!",
    )
}

fn failure(path: &Path, err: &std::io::Error) -> Error {
    Error::gate(
        "MOD-08",
        format!("{}: {err}", path.display()),
        "check artifact directory permissions",
    )
}

/// Every native artifact lives in a declared crate directory and is loaded by source.
pub fn check_native_artifacts(root: &Path) -> Result<(), Error> {
    let library_root = root.join("crates");
    if !library_root.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(&library_root).map_err(|err| failure(&library_root, &err))? {
        let crate_dir = entry.map_err(|err| failure(&library_root, &err))?.path();
        if !crate_dir.is_dir() {
            continue;
        }
        let mut found = Vec::new();
        walk(&crate_dir, &crate_dir, &mut found)?;
        let mut loaded = BTreeSet::new();
        collect_loaded(&crate_dir.join("src"), &mut loaded)?;
        for path in &found {
            if !loaded.contains(path) {
                return Err(violation(
                    path,
                    "artifact is not loaded by include_str!/include_bytes! in src/",
                ));
            }
        }
        for path in &loaded {
            if native(path) && !found.contains(path) {
                return Err(violation(
                    path,
                    "include_str!/include_bytes! loads a native artifact outside a declared crate directory",
                ));
            }
        }
        verify_manifests(&found)?;
    }
    Ok(())
}

fn verify_manifests(artifacts: &[PathBuf]) -> Result<(), Error> {
    let mut directories: BTreeMap<&Path, Vec<&PathBuf>> = BTreeMap::new();
    for artifact in artifacts {
        let Some(parent) = artifact.parent() else {
            continue;
        };
        if matches!(
            parent.file_name().and_then(OsStr::to_str),
            Some("sql" | "resources")
        ) {
            directories.entry(parent).or_default().push(artifact);
        }
    }
    for (directory, files) in directories {
        verify_manifest(directory, &files)?;
    }
    Ok(())
}

fn verify_manifest(directory: &Path, artifacts: &[&PathBuf]) -> Result<(), Error> {
    let manifest = directory.join("MANIFEST.sha256");
    let content = fs::read_to_string(&manifest).map_err(|err| failure(&manifest, &err))?;
    let mut listed = BTreeSet::new();
    for (index, line) in content.lines().enumerate() {
        let name = super::fixtures::fixture_name(line).ok_or_else(|| {
            violation(
                &manifest,
                &format!("invalid MANIFEST.sha256 line {}", index.saturating_add(1)),
            )
        })?;
        if !listed.insert(name.to_owned()) {
            return Err(violation(&manifest, "duplicate MANIFEST.sha256 entry"));
        }
    }
    let mut total_bytes = 0_u64;
    for artifact in artifacts {
        let name = artifact.file_name().and_then(OsStr::to_str).unwrap_or("");
        total_bytes = total_bytes.saturating_add(
            fs::metadata(artifact)
                .map_err(|err| failure(artifact, &err))?
                .len(),
        );
        if !listed.remove(name) {
            return Err(violation(artifact, "missing from MANIFEST.sha256"));
        }
    }
    if let Some(extra) = listed.first() {
        return Err(violation(
            &manifest,
            &format!("unlisted artifact `{extra}`"),
        ));
    }
    if total_bytes > ARTIFACT_DIR_BYTES_MAX {
        return Err(violation(
            directory,
            "artifact directory exceeds its size budget",
        ));
    }
    let status = Command::new("sha256sum")
        .current_dir(directory)
        .args(["-c", "--quiet", "MANIFEST.sha256"])
        .status()
        .map_err(|err| failure(directory, &err))?;
    if !status.success() {
        return Err(violation(
            directory,
            "MANIFEST.sha256 digest verification failed",
        ));
    }
    Ok(())
}

fn walk(dir: &Path, crate_dir: &Path, found: &mut Vec<PathBuf>) -> Result<(), Error> {
    for entry in fs::read_dir(dir).map_err(|err| failure(dir, &err))? {
        let path = entry.map_err(|err| failure(dir, &err))?.path();
        if path.is_dir() {
            walk(&path, crate_dir, found)?;
        } else if native(&path) {
            if !declared(&path, crate_dir) {
                return Err(violation(
                    &path,
                    "native artifact outside a declared migrations/, sql/ or resources/ directory",
                ));
            }
            let size = fs::metadata(&path)
                .map_err(|err| failure(&path, &err))?
                .len();
            if size > ARTIFACT_BYTES_MAX {
                return Err(violation(
                    &path,
                    "artifact exceeds its per-file size budget",
                ));
            }
            found.push(normalize(&path));
        }
    }
    Ok(())
}

fn declared(path: &Path, crate_dir: &Path) -> bool {
    let parent = path.parent().and_then(|item| item.file_name());
    let extension = path
        .extension()
        .and_then(|item| item.to_str())
        .unwrap_or("");
    let mapped = match parent.and_then(|item| item.to_str()) {
        Some("migrations" | "sql") => extension == "sql",
        Some("resources") => matches!(extension, "json" | "toml"),
        _ => false,
    };
    mapped && path.parent().and_then(Path::parent) == Some(crate_dir)
}

fn native(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|item| item.to_str())
        .unwrap_or("");
    if name == "Cargo.toml" {
        return false;
    }
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| NATIVE_EXTENSIONS.contains(&ext))
}

fn collect_loaded(dir: &Path, loaded: &mut BTreeSet<PathBuf>) -> Result<(), Error> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir).map_err(|err| failure(dir, &err))? {
        let path = entry.map_err(|err| failure(dir, &err))?.path();
        if path.is_dir() {
            collect_loaded(&path, loaded)?;
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        let source = fs::read_to_string(&path).map_err(|err| failure(&path, &err))?;
        let file = syn::parse_file(&source).map_err(|err| {
            Error::gate(
                "LINT-03",
                format!("{}:{} {err}", path.display(), err.span().start().line),
                "fix Rust syntax before the artifact inventory can resolve includes",
            )
        })?;
        let file_dir = path.parent().unwrap_or(Path::new("."));
        let mut visitor = IncludeVisitor { file_dir, loaded };
        visitor.visit_file(&file);
    }
    Ok(())
}

struct IncludeVisitor<'a> {
    file_dir: &'a Path,
    loaded: &'a mut BTreeSet<PathBuf>,
}

impl Visit<'_> for IncludeVisitor<'_> {
    fn visit_macro(&mut self, node: &Macro) {
        if (node.path.is_ident("include_str") || node.path.is_ident("include_bytes"))
            && let Ok(Expr::Lit(literal)) = node.parse_body::<Expr>()
            && let Lit::Str(text) = literal.lit
        {
            self.loaded
                .insert(normalize(&self.file_dir.join(text.value())));
        }
        visit::visit_macro(self, node);
    }
}

/// Resolve `.` and `..` lexically so include paths compare with walked artifact paths.
fn normalize(path: &Path) -> PathBuf {
    let mut resolved = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                resolved.pop();
            }
            Component::CurDir => {}
            other => resolved.push(other),
        }
    }
    resolved
}
