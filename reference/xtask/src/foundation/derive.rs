//! Derived artifact regeneration inside a generated foundation (`[GOV-07]`, `[LINT-04]`).

use std::path::Path;
use std::process::Command;

use crate::error::Error;
use crate::release::api;

use super::error;
use super::naming::{self, Naming};

/// Regenerate every artifact derived from the renamed tree.
pub(super) fn refresh(destination: &Path, naming: &Naming) -> Result<(), Error> {
    generate_lockfile(destination, None)?;
    generate_lockfile(destination, Some("fuzz/Cargo.toml"))?;
    api::refresh(destination, |text| naming::substitute(text, naming))?;
    crate::run_command(destination, "cargo", &["fmt", "--all"])?;
    verify_sql_manifest(destination)
}

/// Regenerate one workspace lockfile offline from its manifest.
fn generate_lockfile(destination: &Path, manifest: Option<&str>) -> Result<(), Error> {
    let mut command = Command::new("cargo");
    command
        .current_dir(destination)
        .args(["generate-lockfile", "--offline"]);
    if let Some(manifest) = manifest {
        command.args(["--manifest-path", manifest]);
    }
    let output = command.output().map_err(|err| {
        error::tool(
            format!("cannot run cargo generate-lockfile: {err}"),
            "provision the pinned toolchain",
        )
    })?;
    if !output.status.success() {
        let scope = manifest.unwrap_or("Cargo.toml");
        return Err(Error::gate(
            "BLD-03",
            format!(
                "cargo generate-lockfile --offline for `{scope}` failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
            "populate the local cargo cache from the reference workspace (`cargo fetch --locked`) and retry",
        ));
    }
    Ok(())
}

fn verify_sql_manifest(destination: &Path) -> Result<(), Error> {
    let directory = destination.join("crates/adapter-sqlite/sql");
    let output = Command::new("sha256sum")
        .current_dir(&directory)
        .args(["-c", "MANIFEST.sha256"])
        .output()
        .map_err(|err| {
            error::tool(
                format!("cannot run sha256sum: {err}"),
                "provision coreutils sha256sum",
            )
        })?;
    if !output.status.success() {
        return Err(Error::gate(
            "MOD-07",
            format!(
                "sql/MANIFEST.sha256 does not match its artifacts: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
            "regenerate the sql manifest with OS sha256sum after any artifact change",
        ));
    }
    Ok(())
}
