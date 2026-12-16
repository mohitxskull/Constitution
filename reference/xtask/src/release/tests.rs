//! Live-needle self-tests for the release-evidence verifier (`[GOV-04]`).

use serde_json::{Value, json};

use super::manifest::verify;

const BINARY: &str = "target/reproducible-a/release/demo-ctl";

fn sample() -> Value {
    json!({
        "schema_version": 1,
        "constitution_version": "4.0",
        "profile": "release",
        "commit": "0123456789abcdef0123456789abcdef01234567",
        "host_triple": "x86_64-unknown-linux-gnu",
        "rustc_vv": "rustc 1.96.1\nhost: x86_64-unknown-linux-gnu",
        "features": {"demo-ctl": [], "demo-replay": []},
        "checks": {
            "CONSTITUTION.md": "aa",
            "Cargo.lock": "bb",
            BINARY: "cc",
            "target/reproducible-a/release/demo-replay": "dd",
            "fixtures/MANIFEST.sha256": "ee",
            "crates/adapter-sqlite/migrations/ledger.sql": "ff"
        },
        "tools": {"cargo": "cargo 1.96.1"}
    })
}

fn checks_mut(manifest: &mut Value) -> &mut serde_json::Map<String, Value> {
    manifest
        .get_mut("checks")
        .and_then(Value::as_object_mut)
        .expect("sample checks")
}

#[test]
fn valid_manifest_accepted() {
    verify(&sample(), &sample()).expect("valid manifest");
}

#[test]
fn removed_required_check_rejected() {
    let mut manifest = sample();
    let removed = checks_mut(&mut manifest).remove("Cargo.lock");
    assert!(removed.is_some(), "sample check must exist");
    let err = verify(&manifest, &sample()).expect_err("missing check must fail");
    assert!(err.to_string().contains("Cargo.lock"), "{err}");
}

#[test]
fn changed_binary_digest_rejected() {
    let mut manifest = sample();
    let previous = checks_mut(&mut manifest).insert(BINARY.to_owned(), json!("substituted"));
    assert!(previous.is_some(), "sample binary must exist");
    let err = verify(&manifest, &sample()).expect_err("substituted binary must fail");
    assert!(err.to_string().contains(BINARY), "{err}");
}

#[test]
fn changed_lockfile_digest_rejected() {
    let mut manifest = sample();
    let previous = checks_mut(&mut manifest).insert("Cargo.lock".to_owned(), json!("substituted"));
    assert!(previous.is_some(), "sample lockfile must exist");
    let err = verify(&manifest, &sample()).expect_err("substituted lockfile must fail");
    assert!(err.to_string().contains("Cargo.lock"), "{err}");
}
