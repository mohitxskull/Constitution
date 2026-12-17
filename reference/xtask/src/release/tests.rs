//! Live-needle self-tests for the release-evidence verifier (`[GOV-04]`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use super::manifest::verify;
use super::signing::{sign, verify_signature};

/// The SBOM digest is part of the signed manifest, not a side file.
const SBOM: &str = "target/release/sbom.cdx.json";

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

fn scratch(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("release_signing_{label}_{}", std::process::id()));
    let _existed = fs::remove_dir_all(&dir).is_ok();
    fs::create_dir_all(&dir).expect("scratch directory");
    dir
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn arguments(pairs: &[(&str, &str)]) -> Vec<String> {
    let mut arguments = Vec::new();
    for (flag, value) in pairs {
        arguments.push(format!("--{flag}"));
        arguments.push((*value).to_owned());
    }
    arguments
}

fn key(dir: &Path) -> PathBuf {
    let path = dir.join("release_key");
    let status = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(&path)
        .status()
        .expect("run ssh-keygen");
    assert!(status.success(), "ssh-keygen must create the ephemeral key");
    path
}

fn allowed_signers(dir: &Path, identity: &str, key: &Path) -> PathBuf {
    let mut public = key.as_os_str().to_os_string();
    public.push(".pub");
    let public = fs::read_to_string(PathBuf::from(public)).expect("public key");
    let path = dir.join("allowed_signers");
    fs::write(&path, format!("{identity} {public}")).expect("allowed signers");
    path
}

fn sample_manifest(dir: &Path) -> PathBuf {
    let path = dir.join("manifest.json");
    fs::write(&path, "{\"schema_version\":1,\"profile\":\"release\"}\n").expect("manifest");
    path
}

fn signature(manifest: &Path) -> PathBuf {
    let mut name = manifest.as_os_str().to_os_string();
    name.push(".sig");
    PathBuf::from(name)
}

fn sign_manifest(manifest: &Path, key: &Path, identity: &str) -> Result<(), crate::error::Error> {
    let manifest = text(manifest);
    let key = text(key);
    sign(&arguments(&[
        ("manifest", &manifest),
        ("key-file", &key),
        ("identity", identity),
    ]))
}

fn verify_manifest(
    manifest: &Path,
    allowed: &Path,
    identity: &str,
) -> Result<(), crate::error::Error> {
    verify_signature(manifest, allowed, identity)
}

#[test]
fn signed_manifest_verifies() {
    let dir = scratch("round_trip");
    let key = key(&dir);
    let allowed = allowed_signers(&dir, "release-owner", &key);
    let manifest = sample_manifest(&dir);
    sign_manifest(&manifest, &key, "release-owner").expect("sign");
    assert!(signature(&manifest).is_file());
    verify_manifest(&manifest, &allowed, "release-owner").expect("verify");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn tampered_manifest_rejected() {
    let dir = scratch("tampered");
    let key = key(&dir);
    let allowed = allowed_signers(&dir, "release-owner", &key);
    let manifest = sample_manifest(&dir);
    sign_manifest(&manifest, &key, "release-owner").expect("sign");
    fs::write(&manifest, "{\"schema_version\":2}\n").expect("tamper");
    let err = verify_manifest(&manifest, &allowed, "release-owner")
        .expect_err("tampered manifest must fail");
    assert_eq!(err.rule_id(), "GOV-04");
    assert!(
        err.to_string().contains("signature verification failed"),
        "{err}"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn wrong_identity_rejected() {
    let dir = scratch("wrong_identity");
    let key = key(&dir);
    let allowed = allowed_signers(&dir, "release-owner", &key);
    let manifest = sample_manifest(&dir);
    sign_manifest(&manifest, &key, "release-owner").expect("sign");
    let err =
        verify_manifest(&manifest, &allowed, "intruder").expect_err("wrong identity must fail");
    assert_eq!(err.rule_id(), "GOV-04");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[cfg(unix)]
#[test]
fn world_readable_key_rejected() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("insecure_key");
    let key = key(&dir);
    fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).expect("mode");
    let manifest = sample_manifest(&dir);
    let err = sign_manifest(&manifest, &key, "release-owner").expect_err("insecure key");
    assert_eq!(err.rule_id(), "SEC-03");
    assert!(
        err.to_string().contains("group/other permission bits"),
        "{err}"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn dirty_tree_porcelain_rejected() {
    super::evidence::clean("").expect("clean tree");
    super::evidence::clean(" \n\n").expect("blank porcelain");
    for dirty in [
        " M xtask/src/main.rs\n",
        "?? evidence.json\n",
        "M  tracked\n",
    ] {
        let err = super::evidence::clean(dirty).expect_err("dirty tree");
        assert_eq!(err.rule_id(), "GOV-04");
        assert!(err.to_string().contains("working tree is dirty"), "{err}");
    }
}

#[test]
fn sbom_digest_is_part_of_the_verified_manifest() {
    let mut current = sample();
    checks_mut(&mut current).insert(SBOM.to_owned(), json!("ab"));
    let mut recorded = sample();
    let err = verify(&recorded, &current).expect_err("missing sbom digest");
    assert!(err.to_string().contains(SBOM), "{err}");
    checks_mut(&mut recorded).insert(SBOM.to_owned(), json!("cd"));
    let err = verify(&recorded, &current).expect_err("substituted sbom digest");
    assert!(err.to_string().contains(SBOM), "{err}");
    checks_mut(&mut recorded).insert(SBOM.to_owned(), json!("ab"));
    verify(&recorded, &current).expect("matching sbom digest");
}

#[test]
fn record_check_adds_the_sbom_digest() {
    let mut manifest = sample();
    super::manifest::record_check(&mut manifest, SBOM, "ab".to_owned()).expect("record");
    assert_eq!(
        manifest
            .get("checks")
            .and_then(Value::as_object)
            .and_then(|checks| checks.get(SBOM)),
        Some(&json!("ab"))
    );
    let mut missing = json!({"schema_version": 1});
    let err = super::manifest::record_check(&mut missing, SBOM, "ab".to_owned())
        .expect_err("no checks object");
    assert_eq!(err.rule_id(), "GOV-04");
}

#[test]
fn workspace_binaries_are_discovered_from_metadata() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside the reference root");
    let metadata = cargo_metadata::MetadataCommand::new()
        .current_dir(root)
        .other_options(vec!["--offline".to_owned(), "--locked".to_owned()])
        .exec()
        .expect("workspace metadata");
    let binaries = super::evidence::binaries(&metadata);
    for package in ["demo-ctl", "demo-migrate", "demo-replay"] {
        assert!(
            binaries.contains_key(package),
            "missing `{package}` from {binaries:?}"
        );
    }
    for (package, executables) in &binaries {
        assert!(!executables.is_empty(), "`{package}` has no executable");
    }
}
