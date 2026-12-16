//! Deterministic `CycloneDX` 1.5 SBOM generation from `cargo metadata` (`[GOV-04]`).

use std::collections::BTreeMap;

use cargo_metadata::Metadata;
use serde_json::{Value, json};

/// Subject component recorded in the SBOM metadata.
const SUBJECT: &str = "critical-systems-rust-reference";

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
    let version = metadata
        .workspace_packages()
        .first()
        .map_or_else(|| "0.0.0".to_owned(), |package| package.version.to_string());
    json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "name": SUBJECT,
                "version": version,
            }
        },
        "components": components,
    })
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
