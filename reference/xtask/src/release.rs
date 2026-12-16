//! Release evidence manifest and `CycloneDX` SBOM generation (`[GOV-04]`).
//!
//! Evidence is collected from the locked offline workspace, hashed with the OS
//! `sha256sum` (`[ARCH-06]`), written to `target/release/manifest.json`, and read
//! back through the pure `manifest::verify` step. Signing and the external §22
//! approval are deliberately left to the release owner.

mod error;
mod evidence;
mod manifest;
mod sbom;

#[cfg(test)]
mod tests;

use std::fs;
use std::path::Path;

use crate::error::Error;

/// Collect release evidence, write the manifest and SBOM, then verify the manifest.
///
/// # Errors
///
/// Returns a `[GOV-04]` diagnostic when the reproducible binaries are absent, a
/// required artifact cannot be hashed, metadata cannot be resolved, or the written
/// manifest does not match the collected evidence.
pub fn run(root: &Path) -> Result<(), Error> {
    let metadata = evidence::metadata(root)?;
    let current = evidence::collect(root, &metadata)?;
    let output_dir = root.join("target/release");
    fs::create_dir_all(&output_dir).map_err(|err| {
        error::tool_failure(
            format!("cannot create {}: {err}", output_dir.display()),
            "ensure target/ is writable",
        )
    })?;
    let manifest_path = output_dir.join("manifest.json");
    let sbom_path = output_dir.join("sbom.cdx.json");
    manifest::write_json(&manifest_path, &current)?;
    manifest::write_json(&sbom_path, &sbom::build(&metadata))?;
    let recorded = manifest::read_json(&manifest_path)?;
    manifest::verify(&recorded, &current)?;
    manifest::announce(&manifest_path, &sbom_path)
}
