//! Manifest I/O and the pure release-evidence verifier (`[GOV-04]`).

use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

use serde_json::Value;

use super::error::{invalid, tool_failure};
use crate::error::Error;

/// Scalar manifest fields that must match the current evidence exactly.
const REQUIRED_FIELDS: &[&str] = &[
    "schema_version",
    "constitution_version",
    "profile",
    "commit",
    "host_triple",
    "rustc_vv",
    "features",
    "tools",
];

/// Read a JSON document from `path`.
pub(super) fn read_json(path: &Path) -> Result<Value, Error> {
    let text = fs::read_to_string(path).map_err(|err| {
        tool_failure(
            format!("cannot read {}: {err}", path.display()),
            "regenerate the release manifest",
        )
    })?;
    serde_json::from_str(&text).map_err(|err| {
        tool_failure(
            format!("{} is not valid JSON: {err}", path.display()),
            "regenerate the release manifest",
        )
    })
}

/// Write a pretty JSON document with one trailing newline.
pub(super) fn write_json(path: &Path, value: &Value) -> Result<(), Error> {
    let mut text = serde_json::to_string_pretty(value).map_err(|err| {
        tool_failure(
            format!("cannot serialize {}: {err}", path.display()),
            "fix the evidence value",
        )
    })?;
    text.push('\n');
    fs::write(path, text).map_err(|err| {
        tool_failure(
            format!("cannot write {}: {err}", path.display()),
            "ensure target/release is writable",
        )
    })
}

/// Record one artifact digest in a manifest's `checks` object.
pub(super) fn record_check(manifest: &mut Value, name: &str, digest: String) -> Result<(), Error> {
    let checks = manifest
        .get_mut("checks")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| invalid("release evidence has no `checks` object"))?;
    checks.insert(name.to_owned(), Value::String(digest));
    Ok(())
}

/// Pure comparison of a recorded manifest against freshly collected evidence.
///
/// Every required field and every digest entry expected from the current evidence
/// must be present and identical. Extra recorded digests are stale and rejected.
pub(super) fn verify(manifest: &Value, current: &Value) -> Result<(), Error> {
    for field in REQUIRED_FIELDS {
        let Some(recorded) = manifest.get(*field) else {
            return Err(invalid(format!("release evidence is missing `{field}`")));
        };
        let Some(expected) = current.get(*field) else {
            return Err(invalid(format!("current evidence has no `{field}`")));
        };
        if recorded != expected {
            return Err(invalid(format!(
                "release evidence `{field}` does not match the current value"
            )));
        }
    }
    verify_checks(manifest, current)
}

fn verify_checks(manifest: &Value, current: &Value) -> Result<(), Error> {
    let recorded = manifest
        .get("checks")
        .and_then(Value::as_object)
        .ok_or_else(|| invalid("release evidence is missing `checks`"))?;
    let expected = current
        .get("checks")
        .and_then(Value::as_object)
        .ok_or_else(|| invalid("current evidence is missing `checks`"))?;
    for (name, digest) in expected {
        let Some(recorded_digest) = recorded.get(name) else {
            return Err(invalid(format!(
                "release evidence is missing required check `{name}`"
            )));
        };
        if recorded_digest != digest {
            return Err(invalid(format!(
                "release evidence for `{name}` does not match the current artifact"
            )));
        }
    }
    if let Some(name) = recorded
        .keys()
        .find(|name| !expected.contains_key(name.as_str()))
    {
        return Err(invalid(format!(
            "release evidence has stale check `{name}`"
        )));
    }
    Ok(())
}

/// Report written evidence and the steps that stay with the release owner.
pub(super) fn announce(manifest: &Path, sbom: &Path) -> Result<(), Error> {
    let text = format!(
        "release evidence written (unsigned): {} and {}\n\
         next: `cargo xtask release-sign --manifest <path> --key-file <0600 path> --identity <name>`\n\
         then: `cargo xtask release-verify --manifest <path> --allowed-signers <path> --identity <name>`\n\
         the external §22 approval remains a release-owner step\n",
        manifest.display(),
        sbom.display()
    );
    io::stdout()
        .lock()
        .write_all(text.as_bytes())
        .map_err(|err| {
            tool_failure(
                format!("cannot report release evidence: {err}"),
                "ensure stdout is writable",
            )
        })
}
