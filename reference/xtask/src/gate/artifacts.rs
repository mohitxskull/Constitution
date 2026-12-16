//! Native-language artifact placement and loading inventory (`[MOD-08]`).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::Error;

/// Extensions recognised as foreign-language program text.
const NATIVE_EXTENSIONS: &[&str] = &["sql", "json", "yaml", "yml", "toml", "html", "sh"];

fn violation(path: &Path, detail: &str) -> Error {
    Error::gate(
        "MOD-08",
        format!("{}: {detail}", path.display()),
        "place native artifacts in the owning crate's migrations/ and load them with include_str!/include_bytes!",
    )
}

fn failure(path: &Path, err: &std::io::Error) -> Error {
    Error::gate(
        "MOD-08",
        format!("{}: {err}", path.display()),
        "check artifact directory permissions",
    )
}

/// Every native artifact lives in a crate `migrations/` directory and is loaded by source.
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
        for path in found {
            let name = path
                .file_name()
                .and_then(|item| item.to_str())
                .unwrap_or("");
            if !loaded.contains(name) {
                return Err(violation(
                    &path,
                    "artifact is not loaded by include_str!/include_bytes! in src/",
                ));
            }
        }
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
            found.push(path);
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
        Some("resources") => matches!(extension, "json" | "toml" | "yaml" | "yml" | "html"),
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

fn collect_loaded(dir: &Path, loaded: &mut BTreeSet<String>) -> Result<(), Error> {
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
        for marker in ["include_str!(\"", "include_bytes!(\""] {
            let mut rest = source.as_str();
            while let Some(start) = rest.find(marker) {
                rest = &rest[start.saturating_add(marker.len())..];
                let Some(end) = rest.find('"') else {
                    break;
                };
                if let Some(name) = rest.get(..end).and_then(|path| path.rsplit('/').next()) {
                    loaded.insert(name.to_owned());
                }
                rest = &rest[end..];
            }
        }
    }
    Ok(())
}
