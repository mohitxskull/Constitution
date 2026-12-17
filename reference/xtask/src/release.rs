//! Release evidence manifest and `CycloneDX` SBOM generation (`[GOV-04]`).
//!
//! Evidence is collected from the locked offline workspace, hashed with the OS
//! `sha256sum` (`[ARCH-06]`), written to `target/release/manifest.json`, and read
//! back through the pure `manifest::verify` step. The manifest is signed and
//! verified with the release owner's OpenSSH key; the actual private key and the
//! external §22 approval stay with that owner.

mod error;
mod evidence;
mod manifest;
mod sbom;
mod signing;

pub(crate) mod api;

#[cfg(test)]
mod tests;

use std::fs;
use std::path::Path;

use crate::error::Error;

#[doc(inline)]
pub(crate) use evidence::{binaries, require_clean};
#[doc(inline)]
pub(crate) use signing::{sign, verify};

/// Workspace-relative SBOM path; its digest is part of the signed manifest.
const SBOM_CHECK: &str = "target/release/sbom.cdx.json";

/// Collect release evidence, write the manifest and SBOM, then verify the manifest.
///
/// # Errors
///
/// Returns a `[GOV-04]` diagnostic when the working tree is dirty, the
/// reproducible binaries are absent, a required artifact cannot be hashed,
/// metadata cannot be resolved, or the written manifest does not match the
/// collected evidence.
pub fn run(root: &Path) -> Result<(), Error> {
    let metadata = evidence::metadata(root)?;
    let mut current = evidence::collect(root, &metadata)?;
    let output_dir = root.join("target/release");
    fs::create_dir_all(&output_dir).map_err(|err| {
        error::tool_failure(
            format!("cannot create {}: {err}", output_dir.display()),
            "ensure target/ is writable",
        )
    })?;
    let manifest_path = output_dir.join("manifest.json");
    let sbom_path = root.join(SBOM_CHECK);
    manifest::write_json(&sbom_path, &sbom::build(&metadata))?;
    manifest::record_check(&mut current, SBOM_CHECK, evidence::digest(&sbom_path)?)?;
    manifest::write_json(&manifest_path, &current)?;
    let recorded = manifest::read_json(&manifest_path)?;
    manifest::verify(&recorded, &current)?;
    manifest::announce(&manifest_path, &sbom_path)
}
