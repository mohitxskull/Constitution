//! Declared production edges include optional and target-specific dependencies.
//! Resolve local identities by directory so aliases cannot change layer membership.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use cargo_metadata::{CargoOpt, DependencyKind, MetadataCommand, PackageId};
use toml::{Table, Value};

use syn::{Attribute, Meta, Token, punctuated::Punctuated};

use crate::error::Error;

fn invalid(path: &Path, detail: impl std::fmt::Display) -> Error {
    Error::gate(
        "ARCH-08",
        format!("{}: {detail}", path.display()),
        "correct the Cargo manifest and workspace paths",
    )
}

fn unknown_layer(path: &Path, name: &str) -> Error {
    Error::gate(
        "ARCH-07",
        format!("`{}` is not a §1.2 crate layer (`{name}`)", path.display()),
        "name it core, ports, test-support, engine-<domain>, or adapter-<target> under crates/",
    )
}

/// §1.2 layer for a `crates/<name>` directory, or `None` when the name is not a layer.
fn crate_layer(name: &str) -> Option<&'static str> {
    match name {
        "core" => Some("core"),
        "ports" => Some("ports"),
        "test-support" => Some("test-support"),
        _ if name.starts_with("engine-") => Some("engine"),
        _ if name.starts_with("adapter-") => Some("adapter"),
        _ => None,
    }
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
    if table
        .get("lints")
        .and_then(|lints| lints.get("workspace"))
        .and_then(Value::as_bool)
        != Some(true)
    {
        return Err(invalid(
            path,
            "set [lints] workspace = true so the workspace lint policy applies",
        ));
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
    check_feature_discipline(&member.join("Cargo.toml"), member, &table)?;
    let targets = table
        .get("target")
        .and_then(Value::as_table)
        .into_iter()
        .flat_map(Table::values)
        .filter_map(Value::as_table);
    let mut edges = BTreeSet::new();
    for section in std::iter::once(&table).chain(targets) {
        let dependencies = [("dependencies", true), ("build-dependencies", false)]
            .into_iter()
            .flat_map(|(key, production)| {
                section
                    .get(key)
                    .and_then(Value::as_table)
                    .into_iter()
                    .flatten()
                    .map(move |(alias, spec)| (production, alias, spec))
            });
        for (production, alias, spec) in dependencies {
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
            if alias == "workspace-hack" || package == "workspace-hack" {
                return Err(Error::gate(
                    "ARCH-09",
                    format!("{} depends on the banned workspace-hack", member.display()),
                    "remove workspace-hack and resolve one feature set per binary",
                ));
            }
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
            // Build dependencies execute at compile time but never establish production
            // use, so they are layer-checked without entering the resolved DAG.
            if production && let Some(local) = path {
                edges.insert(local);
            }
        }
    }
    Ok(edges)
}

/// Feature isolation (`[ARCH-09]`) and proc-macro exclusion (`[SAFE-13]`) for `L0`/`L1`/`L2b`.
fn check_feature_discipline(manifest: &Path, member: &Path, table: &Table) -> Result<(), Error> {
    let layer = member
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    if !(matches!(layer, "core" | "ports") || layer.starts_with("engine-")) {
        return Ok(());
    }
    if table.contains_key("features") {
        return Err(Error::gate(
            "ARCH-09",
            format!(
                "`{}` declares [features] in an L0/L1/L2b crate",
                manifest.display()
            ),
            "keep features in bins/* and adapter selection",
        ));
    }
    let library = table.get("lib").and_then(Value::as_table);
    let proc_macro = library
        .and_then(|lib| lib.get("proc-macro"))
        .and_then(Value::as_bool)
        == Some(true)
        || library
            .and_then(|lib| lib.get("crate-type"))
            .and_then(Value::as_array)
            .is_some_and(|types| types.iter().any(|kind| kind.as_str() == Some("proc-macro")));
    if proc_macro {
        return Err(Error::gate(
            "SAFE-13",
            format!(
                "`{}` is a proc-macro crate in an L0/L1/L2b layer",
                manifest.display()
            ),
            "move proc-macros out of the synchronous product layers",
        ));
    }
    Ok(())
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
        _ => {
            if member.starts_with(root.join("crates")) && crate_layer(layer).is_none() {
                return Err(unknown_layer(member, layer));
            }
            return Ok(());
        }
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
    if workspace
        .get("workspace")
        .and_then(|item| item.get("dependencies"))
        .and_then(Value::as_table)
        .is_some_and(|deps| deps.contains_key("workspace-hack"))
    {
        return Err(Error::gate(
            "ARCH-09",
            "workspace dependencies declare the banned workspace-hack",
            "remove workspace-hack and resolve one feature set per binary",
        ));
    }
    let core = root.join("crates/core");
    let mut declared = BTreeMap::new();
    let tooling = root.join("xtask");
    declared.insert(tooling.clone(), check_edges(&root, &tooling, &workspace)?);
    let source = fs::read_to_string(core.join("src/lib.rs")).map_err(|err| invalid(&core, err))?;
    if !no_std_lock(&source) {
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
    verify(&root, &declared)
}

pub(super) fn check_member_skeleton(folder: &str, path: &Path, name: &str) -> Result<(), Error> {
    if name == "workspace-hack" {
        return Err(Error::gate(
            "ARCH-09",
            format!("`{}` is the banned workspace-hack crate", path.display()),
            "remove workspace-hack and resolve one feature set per binary",
        ));
    }
    if folder == "bins" {
        return check_layer_skeleton(
            path,
            &["main.rs", "cli.rs", "config.rs", "run.rs", "output.rs"],
        );
    }
    match crate_layer(name) {
        Some("engine") => check_layer_skeleton(
            path,
            &[
                "config.rs",
                "state.rs",
                "step.rs",
                "interlock.rs",
                "reconcile.rs",
                "error.rs",
            ],
        ),
        Some("adapter") => {
            check_layer_skeleton(path, &["config.rs", "codec.rs", "driver.rs", "error.rs"])
        }
        Some(_) => Ok(()),
        None => Err(unknown_layer(path, name)),
    }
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

/// Whether `source` really carries the inner `#![cfg_attr(not(test), no_std)]` lock.
///
/// Parses Rust syntax instead of matching text, so the same bytes inside a comment or a
/// string literal cannot satisfy the `L0` compiler lock.
pub(super) fn no_std_lock(source: &str) -> bool {
    let Ok(file) = syn::parse_file(source) else {
        return false;
    };
    file.attrs.iter().any(is_not_test_no_std)
}

fn is_not_test_no_std(attr: &Attribute) -> bool {
    if !attr.path().is_ident("cfg_attr") {
        return false;
    }
    let Meta::List(list) = &attr.meta else {
        return false;
    };
    let Ok(args) = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) else {
        return false;
    };
    let mut args = args.iter();
    let Some(Meta::List(predicate)) = args.next() else {
        return false;
    };
    if !predicate.path.is_ident("not") {
        return false;
    }
    let Ok(inner) = predicate.parse_args::<Meta>() else {
        return false;
    };
    inner.path().is_ident("test")
        && args
            .next()
            .is_some_and(|meta| meta.path().is_ident("no_std"))
        && args.next().is_none()
}

// ---------------------------------------------------------------------------
// Closed workspace graph compared with Cargo's locked resolution.
// ---------------------------------------------------------------------------

type Graph = BTreeMap<PathBuf, BTreeSet<PathBuf>>;

fn graph_invalid(detail: impl Into<String>) -> Error {
    Error::gate(
        "ARCH-06",
        detail,
        "check workspace membership, explicit local paths and the offline lockfile",
    )
}

pub(super) fn verify(root: &Path, declared: &Graph) -> Result<(), Error> {
    let metadata = MetadataCommand::new()
        .current_dir(root)
        .features(CargoOpt::AllFeatures)
        .other_options(vec!["--offline".to_owned(), "--locked".to_owned()])
        .exec()
        .map_err(|err| graph_invalid(format!("cargo metadata failed: {err}")))?;
    let mut members = BTreeMap::new();
    for package in metadata.workspace_packages() {
        let parent = package
            .manifest_path
            .parent()
            .ok_or_else(|| graph_invalid("missing manifest parent"))?;
        members.insert(&package.id, parent.as_std_path().to_owned());
    }
    let resolve = metadata
        .resolve
        .as_ref()
        .ok_or_else(|| graph_invalid("missing Cargo resolution"))?;
    let local_ids: BTreeSet<_> = metadata
        .packages
        .iter()
        .filter(|package| package.source.is_none())
        .map(|package| &package.id)
        .collect();
    let mut resolved = Graph::new();
    for node in &resolve.nodes {
        let mut edges = BTreeSet::new();
        for dep in &node.deps {
            if !dep
                .dep_kinds
                .iter()
                .any(|kind| kind.kind == DependencyKind::Normal)
            {
                continue;
            }
            if let Some(target) = members.get(&dep.pkg) {
                edges.insert(target.clone());
                continue;
            }
            if local_ids.contains(&dep.pkg) {
                return Err(graph_invalid(format!(
                    "local dependency outside workspace: {}",
                    dep.pkg
                )));
            }
        }
        record_node(&members, &mut resolved, &node.id, edges)?;
    }
    super::compile_time::check(&metadata)?;
    compare(root, declared, &resolved)
}

fn record_node(
    members: &BTreeMap<&PackageId, PathBuf>,
    graph: &mut Graph,
    id: &PackageId,
    edges: BTreeSet<PathBuf>,
) -> Result<(), Error> {
    if let Some(path) = members.get(id) {
        graph.insert(path.clone(), edges);
    } else if !edges.is_empty() {
        return Err(graph_invalid(format!(
            "external package {id} depends on workspace code"
        )));
    }
    Ok(())
}

pub(super) fn compare(root: &Path, declared: &Graph, resolved: &Graph) -> Result<(), Error> {
    for member in declared.keys().chain(resolved.keys()) {
        if declared.get(member) != resolved.get(member) {
            return Err(graph_invalid(format!(
                "{}: declaration {:?} differs from Cargo {:?}",
                member.display(),
                declared.get(member),
                resolved.get(member)
            )));
        }
    }
    let mut frontier: BTreeSet<_> = resolved
        .keys()
        .filter(|path| path.starts_with(root.join("bins")))
        .collect();
    let mut reached = frontier.clone();
    // Keep all paths in each frontier. A direct shortcut must not hide a longer chain.
    for _ in 0..3 {
        frontier = frontier
            .iter()
            .filter_map(|path| resolved.get(*path))
            .flatten()
            .collect();
        reached.extend(&frontier);
    }
    if let Some(path) = frontier
        .iter()
        .find(|path| resolved.get(**path).is_some_and(|deps| !deps.is_empty()))
    {
        return Err(Error::gate(
            "ARCH-10",
            format!("{} extends a four-crate chain", path.display()),
            "remove the extra production layer",
        ));
    }
    for path in resolved.keys() {
        if path.starts_with(root.join("crates"))
            && path != &root.join("crates/test-support")
            && !reached.contains(path)
        {
            return Err(Error::gate(
                "ARCH-05",
                format!("{} is unreachable from production binaries", path.display()),
                "wire the library into production or remove it",
            ));
        }
    }
    Ok(())
}
