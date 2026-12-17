//! Deterministic `CycloneDX` 1.5 SBOM generation from `cargo metadata` (`[GOV-04]`).

use std::collections::BTreeMap;

use cargo_metadata::{Metadata, Package};
use serde_json::{Value, json};

/// Build one component per resolved package, ordered by name then version.
pub(super) fn build(metadata: &Metadata) -> Value {
    let mut packages: BTreeMap<(String, String), Option<String>> = BTreeMap::new();
    for package in &metadata.packages {
        packages.insert(
            (
                package.name.as_ref().to_owned(),
                package.version.to_string(),
            ),
            package.license.clone(),
        );
    }
    let components: Vec<Value> = packages
        .into_iter()
        .map(|((name, version), license)| component(&name, &version, license.as_deref()))
        .collect();
    let identity = identity(metadata);
    let name = identity.map_or_else(
        || "workspace".to_owned(),
        |package| project_name(&package.name),
    );
    let version =
        identity.map_or_else(|| "0.0.0".to_owned(), |package| package.version.to_string());
    json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "name": name,
                "version": version,
            }
        },
        "components": components,
    })
}

/// Subject package: the root package, else the mandated `L0` package.
///
/// A virtual workspace has no root package, so the `L0` package at
/// `crates/core` (always named `<project>-core`; `[ARCH-07]`) carries the
/// project identity.
fn identity(metadata: &Metadata) -> Option<&Package> {
    metadata.root_package().or_else(|| {
        metadata
            .workspace_packages()
            .into_iter()
            .find(|package| package.name.as_ref().ends_with("-core"))
    })
}

/// Project identity from a package name: `flight-control-core` becomes `flight-control`.
fn project_name(package: &str) -> String {
    package
        .strip_suffix("-core")
        .map_or_else(|| package.to_owned(), str::to_owned)
}

fn component(name: &str, version: &str, license: Option<&str>) -> Value {
    let mut fields = serde_json::Map::new();
    fields.insert("type".to_owned(), Value::String("library".to_owned()));
    fields.insert("name".to_owned(), Value::String(name.to_owned()));
    fields.insert("version".to_owned(), Value::String(version.to_owned()));
    fields.insert(
        "purl".to_owned(),
        Value::String(format!("pkg:cargo/{name}@{version}")),
    );
    if let Some(license) = license {
        fields.insert("licenses".to_owned(), json!([{"expression": license}]));
    }
    Value::Object(fields)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::fs;
    use std::path::{Path, PathBuf};

    use cargo_metadata::MetadataCommand;
    use serde_json::Value;

    use super::{build, project_name};

    #[test]
    fn project_name_strips_the_l0_suffix() {
        assert_eq!(project_name("demo-core"), "demo");
        assert_eq!(project_name("flight-control-core"), "flight-control");
        assert_eq!(project_name("test-support"), "test-support");
    }

    /// Materializing the reference tree and rebuilding its public API snapshots is
    /// the expensive part, so this end-to-end check is an explicit lane.
    #[test]
    #[ignore = "materializes the reference workspace and runs cargo generate-lockfile, cargo fmt and cargo public-api"]
    fn generated_foundation_keeps_identifiers_lockfiles_and_subject() {
        let reference = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask lives inside the reference root")
            .to_path_buf();
        let destination =
            std::env::temp_dir().join(format!("foundation_e2e_{}", std::process::id()));
        let _existed = fs::remove_dir_all(&destination).is_ok();
        let arguments = vec![
            "--name".to_owned(),
            "flight-control".to_owned(),
            "--destination".to_owned(),
            destination.to_str().expect("UTF-8 scratch path").to_owned(),
        ];
        crate::foundation::run(&reference, &arguments).expect("generate foundation");

        assert_generator_sources_untouched(&reference, &destination);
        assert_lockfiles(&reference, &destination);
        assert_identifiers(&destination);
        assert_subject(&destination);
        fs::remove_dir_all(&destination).expect("cleanup generated foundation");
    }

    fn assert_generator_sources_untouched(reference: &Path, destination: &Path) {
        for relative in [
            "xtask/src/foundation.rs",
            "xtask/src/foundation/copy.rs",
            "xtask/src/foundation/derive.rs",
            "xtask/src/foundation/naming.rs",
        ] {
            let expected = fs::read(reference.join(relative)).expect("reference generator source");
            let actual = fs::read(destination.join(relative)).expect("generated generator source");
            assert_eq!(actual, expected, "`{relative}` must not rewrite itself");
        }
    }

    fn assert_lockfiles(reference: &Path, destination: &Path) {
        for relative in [
            "assurance/domain_arithmetic/Cargo.lock",
            "assurance/probe/Cargo.lock",
            "assurance/tokei/Cargo.lock",
        ] {
            assert_eq!(
                fs::read(destination.join(relative)).expect("preserved assurance lockfile"),
                fs::read(reference.join(relative)).expect("reference assurance lockfile"),
                "`{relative}` must survive materialization verbatim"
            );
        }
        let fuzz = fs::read_to_string(destination.join("fuzz/Cargo.lock")).expect("fuzz lockfile");
        assert!(
            !fuzz.contains("name = \"demo-"),
            "fuzz lockfile still names the reference: {fuzz}"
        );
        assert!(
            fuzz.contains("name = \"flight-control-adapter-memory\""),
            "fuzz lockfile must name the generated project: {fuzz}"
        );
        let root = fs::read_to_string(destination.join("Cargo.lock")).expect("root lockfile");
        assert!(
            !root.contains("name = \"demo-"),
            "root lockfile still names the reference"
        );
        assert!(
            root.contains("name = \"flight-control-core\""),
            "root lockfile must name the generated project"
        );
    }

    fn assert_identifiers(destination: &Path) {
        let conformance = fs::read_to_string(destination.join("xtask/src/conformance.rs"))
            .expect("generated conformance source");
        assert!(
            conformance.contains("Evidence::Demonstrated"),
            "the English word `Demonstrated` must survive substitution"
        );
        // Assemble the needle so this test's own source never contains it.
        let mangled = ["FlightControl", "nstrated"].concat();
        let mut pending = vec![destination.to_path_buf()];
        while let Some(directory) = pending.pop() {
            for entry in fs::read_dir(&directory).expect("generated tree") {
                scan_source(&entry.expect("generated entry"), &mut pending, &mangled);
            }
        }
    }

    /// Queue a nested directory or reject a mangled identifier in one Rust source.
    fn scan_source(entry: &fs::DirEntry, pending: &mut Vec<PathBuf>, mangled: &str) {
        let path = entry.path();
        if path.is_dir() {
            if entry.file_name() != OsStr::new("target") {
                pending.push(path);
            }
            return;
        }
        if path.extension().and_then(OsStr::to_str) != Some("rs") {
            return;
        }
        let text = fs::read_to_string(&path).expect("generated Rust source");
        assert!(
            !text.contains(mangled),
            "{} contains a mangled identifier",
            path.display()
        );
    }

    fn assert_subject(destination: &Path) {
        let metadata = MetadataCommand::new()
            .current_dir(destination)
            .other_options(vec!["--offline".to_owned(), "--locked".to_owned()])
            .exec()
            .expect("generated workspace metadata");
        let sbom: Value = build(&metadata);
        assert_eq!(
            sbom.pointer("/metadata/component/name")
                .and_then(Value::as_str),
            Some("flight-control"),
            "SBOM subject must be the generated project, not the reference"
        );
    }
}
