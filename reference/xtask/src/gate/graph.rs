//! Compare the closed workspace with Cargo's locked resolution, including optional edges.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use cargo_metadata::{CargoOpt, DependencyKind, MetadataCommand, PackageId};

use crate::error::Error;

type Graph = BTreeMap<PathBuf, BTreeSet<PathBuf>>;

fn invalid(detail: impl Into<String>) -> Error {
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
        .map_err(|err| invalid(format!("cargo metadata failed: {err}")))?;
    let mut members = BTreeMap::new();
    for package in metadata.workspace_packages() {
        let parent = package
            .manifest_path
            .parent()
            .ok_or_else(|| invalid("missing manifest parent"))?;
        members.insert(&package.id, parent.as_std_path().to_owned());
    }
    let resolve = metadata
        .resolve
        .as_ref()
        .ok_or_else(|| invalid("missing Cargo resolution"))?;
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
                return Err(invalid(format!(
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
        return Err(invalid(format!(
            "external package {id} depends on workspace code"
        )));
    }
    Ok(())
}

pub(super) fn compare(root: &Path, declared: &Graph, resolved: &Graph) -> Result<(), Error> {
    for member in declared.keys().chain(resolved.keys()) {
        if declared.get(member) != resolved.get(member) {
            return Err(invalid(format!(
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
