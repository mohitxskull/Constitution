//! Declared production edges include optional and target-specific dependencies.
//! Resolve local identities by directory so aliases cannot change layer membership.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use toml::{Table, Value};

use crate::error::Error;

fn invalid(path: &Path, detail: impl std::fmt::Display) -> Error {
    Error::gate(
        "ARCH-08",
        format!("{}: {detail}", path.display()),
        "correct the Cargo manifest and workspace paths",
    )
}

fn read_table(path: &Path) -> Result<Table, Error> {
    fs::read_to_string(path)
        .map_err(|err| invalid(path, err))?
        .parse()
        .map_err(|err| invalid(path, err))
}

pub(super) fn check_member_manifest(path: &Path) -> Result<Table, Error> {
    let table = read_table(path)?;
    let package = table
        .get("package")
        .and_then(Value::as_table)
        .ok_or_else(|| invalid(path, "missing [package]"))?;
    for key in ["name", "description"] {
        if package
            .get(key)
            .and_then(Value::as_str)
            .is_none_or(|text| text.trim().is_empty())
        {
            return Err(invalid(path, format!("missing non-empty package.{key}")));
        }
    }
    if package.get("readme").and_then(Value::as_bool) != Some(false) {
        return Err(invalid(path, "set package.readme = false"));
    }
    Ok(table)
}

fn directory(path: &Path) -> Result<PathBuf, Error> {
    path.canonicalize().map_err(|err| invalid(path, err))
}

pub(super) fn check_edges(
    root: &Path,
    member: &Path,
    workspace: &Table,
) -> Result<BTreeSet<PathBuf>, Error> {
    let table = check_member_manifest(&member.join("Cargo.toml"))?;
    let targets = table
        .get("target")
        .and_then(Value::as_table)
        .into_iter()
        .flat_map(Table::values)
        .filter_map(Value::as_table);
    let mut edges = BTreeSet::new();
    for section in std::iter::once(&table).chain(targets) {
        for (alias, spec) in section
            .get("dependencies")
            .and_then(Value::as_table)
            .into_iter()
            .flatten()
        {
            let inherited = spec.get("workspace").and_then(Value::as_bool) == Some(true);
            let (anchor, declaration) = if inherited {
                let dep = workspace
                    .get("workspace")
                    .and_then(|item| item.get("dependencies"))
                    .and_then(|deps| deps.get(alias))
                    .ok_or_else(|| {
                        invalid(member, format!("unknown inherited dependency {alias}"))
                    })?;
                (root, dep)
            } else {
                (member, spec)
            };
            let path = declaration
                .get("path")
                .and_then(Value::as_str)
                .map(|relative| directory(&anchor.join(relative)))
                .transpose()?;
            let package = declaration
                .get("package")
                .and_then(Value::as_str)
                .unwrap_or(alias);
            if member == root.join("xtask")
                && ["git", "registry", "registry-index"]
                    .iter()
                    .any(|key| declaration.get(key).is_some())
            {
                return Err(Error::gate(
                    "ARCH-06",
                    "unexpected xtask dependency source",
                    "use the default registry",
                ));
            }
            enforce_layer(root, member, path.as_deref(), package)?;
            if let Some(local) = path {
                edges.insert(local);
            }
        }
    }
    Ok(edges)
}

fn enforce_layer(
    root: &Path,
    member: &Path,
    local: Option<&Path>,
    package: &str,
) -> Result<(), Error> {
    if local.is_some_and(|path| {
        path == root.join("xtask")
            || path == root.join("crates/test-support")
            || path.starts_with(root.join("bins"))
    }) {
        return Err(Error::gate(
            "ARCH-05",
            format!("{} depends on {package}", member.display()),
            "remove the production edge to a binary or test harness",
        ));
    }
    if member.starts_with(root.join("bins")) {
        return Ok(());
    }
    let layer = member
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| invalid(member, "invalid member path"))?;
    let core = local == Some(root.join("crates/core").as_path());
    let ports = local == Some(root.join("crates/ports").as_path());
    let rule = match layer {
        "core" => "ARCH-01",
        "ports" if !core => "ARCH-02",
        "xtask"
            if !matches!(
                package,
                "toml" | "cargo_metadata" | "syn" | "proc-macro2" | "serde_json"
            ) || local.is_some() =>
        {
            "ARCH-06"
        }
        _ if layer.starts_with("engine-") && !(core || ports) => "ARCH-02",
        _ if layer.starts_with("adapter-") && local.is_some() && !(core || ports) => "ARCH-04",
        _ => return Ok(()),
    };
    Err(Error::gate(
        rule,
        format!(
            "{} declares forbidden dependency {package}",
            member.display()
        ),
        "remove the edge or route through the allowed §1 layers",
    ))
}

pub(super) fn check_dag_and_manifests(root: &Path) -> Result<(), Error> {
    let root = directory(root)?;
    let workspace = read_table(&root.join("Cargo.toml"))?;
    let core = root.join("crates/core");
    let mut declared = BTreeMap::new();
    let tooling = root.join("xtask");
    declared.insert(tooling.clone(), check_edges(&root, &tooling, &workspace)?);
    let source = fs::read_to_string(core.join("src/lib.rs")).map_err(|err| invalid(&core, err))?;
    if !source.contains("#![cfg_attr(not(test), no_std)]") {
        return Err(Error::gate(
            "ARCH-01",
            "missing no_std lock",
            "add #![cfg_attr(not(test), no_std)] to crates/core/src/lib.rs",
        ));
    }

    for folder in ["crates", "bins"] {
        let parent = root.join(folder);
        for entry in fs::read_dir(&parent).map_err(|err| invalid(&parent, err))? {
            let path = entry.map_err(|err| invalid(&parent, err))?.path();
            if !path.is_dir() {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|item| item.to_str())
                .ok_or_else(|| invalid(&path, "invalid member name"))?;
            check_member_skeleton(folder, &path, name)?;
            declared.insert(path.clone(), check_edges(&root, &path, &workspace)?);
        }
    }
    super::graph::verify(&root, &declared)
}

fn check_member_skeleton(folder: &str, path: &Path, name: &str) -> Result<(), Error> {
    if folder == "bins" {
        return check_layer_skeleton(
            path,
            &["main.rs", "cli.rs", "config.rs", "run.rs", "output.rs"],
        );
    }
    if name.starts_with("engine-") {
        return check_layer_skeleton(
            path,
            &[
                "config.rs",
                "state.rs",
                "step.rs",
                "interlock.rs",
                "reconcile.rs",
                "error.rs",
            ],
        );
    }
    if name.starts_with("adapter-") {
        return check_layer_skeleton(path, &["config.rs", "codec.rs", "driver.rs", "error.rs"]);
    }
    Ok(())
}

fn check_layer_skeleton(crate_dir: &Path, required_files: &[&str]) -> Result<(), Error> {
    let src_dir = crate_dir.join("src");
    for file in required_files {
        if !src_dir.join(file).exists() {
            return Err(Error::gate(
                "ARCH-07",
                format!(
                    "`{}` is missing mandatory skeleton file `src/{file}`",
                    crate_dir.display()
                ),
                format!(
                    "create `{}/src/{file}` per §1.2 layer anatomy",
                    crate_dir.display()
                ),
            ));
        }
    }
    Ok(())
}
