//! Executable architecture gate coordinator (`[LINT-03]`) with live-needle self-tests.

mod artifacts;
mod budget;
mod checks;
mod compile_time;
mod fixtures;
pub(crate) mod manifest;
mod root;
pub(crate) mod source;
mod syntax;
mod traceability;

use std::path::Path;

use crate::conformance;
use crate::error::Error;
use fixtures::check_fixtures_manifest;
use root::{
    check_agents_pointer, check_closed_root, check_constitution_integrity,
    check_constitution_version, check_readme_budget,
};

/// Run all static architecture checks against `root`.
///
/// # Errors
///
/// Returns a typed 3-part [`Error`] on the first constitutional violation.
pub fn run_all(root: &Path, pinned_version: &str) -> Result<(), Error> {
    check_closed_root(root)?;
    check_constitution_version(root, pinned_version)?;
    check_constitution_integrity(root)?;
    conformance::check(root)?;
    check_agents_pointer(root)?;
    check_readme_budget(root)?;
    checks::check_build_config(root)?;
    check_fixtures_manifest(root)?;
    source::check_tree_rules(root)?;
    manifest::check_dag_and_manifests(root)?;
    artifacts::check_native_artifacts(root)?;
    Ok(())
}

#[cfg(test)]
mod tests;
