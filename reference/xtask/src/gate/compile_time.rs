//! Reviewed allowlist for third-party compile-time code (`[DEP-04]`).
//!
//! `build.rs` and proc-macros execute with the developer's authority even when the
//! crate contains no `unsafe`, so every reachable one must be named here.

use std::collections::{BTreeMap, BTreeSet};

use cargo_metadata::{DependencyKind, Metadata, PackageId, TargetKind};

use crate::error::Error;

/// Package, owning concern, and purpose. Every entry must still be present in the graph.
pub(super) const ALLOWLIST: &[(&str, &str, &str)] = &[
    (
        "libsqlite3-sys",
        "storage",
        "links the bundled SQLite C library for rusqlite",
    ),
    (
        "cpufeatures",
        "crypto",
        "detects CPU features for sha2 at compile time",
    ),
    (
        "libc",
        "platform",
        "provides target C definitions and build-time configuration",
    ),
    (
        "rustix",
        "platform",
        "selects the linux_raw or libc filesystem backend at compile time",
    ),
];

fn invalid(detail: impl Into<String>) -> Error {
    Error::gate(
        "DEP-04",
        detail,
        "review the compile-time dependency and update the allowlist with owner and purpose",
    )
}

/// Fail on any unlisted build script or proc-macro in the production dependency graph.
pub(super) fn check(metadata: &Metadata) -> Result<(), Error> {
    let resolve = metadata
        .resolve
        .as_ref()
        .ok_or_else(|| invalid("missing Cargo resolution"))?;
    let roots: Vec<&PackageId> = metadata
        .workspace_packages()
        .iter()
        .filter(|package| {
            package
                .manifest_path
                .parent()
                .is_some_and(|parent| !matches!(parent.file_name(), Some("xtask" | "test-support")))
        })
        .map(|package| &package.id)
        .collect();
    let mut reachable: BTreeSet<&PackageId> = BTreeSet::new();
    let mut frontier = roots;
    while let Some(id) = frontier.pop() {
        if !reachable.insert(id) {
            continue;
        }
        let Some(node) = resolve.nodes.iter().find(|node| &node.id == id) else {
            continue;
        };
        for dependency in &node.deps {
            if dependency
                .dep_kinds
                .iter()
                .any(|kind| matches!(kind.kind, DependencyKind::Normal | DependencyKind::Build))
            {
                frontier.push(&dependency.pkg);
            }
        }
    }
    let members: BTreeSet<&PackageId> = metadata.workspace_members.iter().collect();
    let mut found = BTreeMap::new();
    for package in &metadata.packages {
        if members.contains(&package.id) || !reachable.contains(&package.id) {
            continue;
        }
        let compile_time = package.targets.iter().any(|target| {
            target
                .kind
                .iter()
                .any(|kind| matches!(kind, TargetKind::CustomBuild | TargetKind::ProcMacro))
        });
        if compile_time {
            found.insert(package.name.as_ref(), package.id.repr.clone());
        }
    }
    audit(&found)
}

/// Compare the discovered set with the reviewed allowlist in both directions.
pub(super) fn audit(found: &BTreeMap<&str, String>) -> Result<(), Error> {
    let allowed: BTreeSet<&str> = ALLOWLIST.iter().map(|(name, _, _)| *name).collect();
    if let Some(name) = found.keys().find(|name| !allowed.contains(**name)) {
        return Err(invalid(format!(
            "unlisted compile-time crate `{name}` in the production graph"
        )));
    }
    if let Some(name) = allowed.iter().find(|name| !found.contains_key(**name)) {
        return Err(invalid(format!(
            "stale allowlist entry `{name}` is no longer in the production graph"
        )));
    }
    Ok(())
}
