//! Public API snapshot ownership shared by the `public-api` lane and the foundation generator.

use std::ffi::OsStr;
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::error::{Error, ErrorKind};

/// Package-to-snapshot pairs: the release lane compares them, the generator refreshes them.
pub(crate) const SNAPSHOTS: &[(&str, &str)] = &[
    ("demo-core", "public_api_demo_core.txt"),
    ("demo-ports", "public_api_demo_ports.txt"),
    ("demo-engine-control", "public_api_demo_engine_control.txt"),
    ("demo-adapter-memory", "public_api_demo_adapter_memory.txt"),
    ("demo-adapter-sqlite", "public_api_demo_adapter_sqlite.txt"),
    ("test-support", "public_api_test_support.txt"),
];

fn failure(package: &str, detail: &str) -> Error {
    Error::new(
        ErrorKind::CommandFailed,
        "EXT-02",
        format!("public API check for `{package}` failed: {detail}"),
        "install cargo-public-api and keep the offline toolchain available",
    )
}

/// Run `cargo public-api --simplified -p <package>` and capture its stdout.
fn invoke(root: &Path, package: &str) -> Result<Vec<u8>, Error> {
    let output = Command::new("cargo")
        .current_dir(root)
        .env("CARGO_NET_OFFLINE", "true")
        .args(["public-api", "--simplified", "-p", package])
        .output()
        .map_err(|err| failure(package, &err.to_string()))?;
    if !output.status.success() {
        return Err(failure(package, &String::from_utf8_lossy(&output.stderr)));
    }
    Ok(output.stdout)
}

/// Compare every live public API surface with its committed snapshot.
pub(crate) fn check(root: &Path) -> Result<(), Error> {
    for &(package, snapshot) in SNAPSHOTS {
        let output = invoke(root, package)?;
        let expected = fs::read(root.join("fixtures").join(snapshot))
            .map_err(|err| failure(package, &err.to_string()))?;
        if output != expected {
            let actual = root.join("target/public-api").join(snapshot);
            fs::create_dir_all(actual.parent().map_or(root, Path::new))
                .map_err(|err| failure(package, &err.to_string()))?;
            fs::write(&actual, &output).map_err(|err| failure(package, &err.to_string()))?;
            return Err(failure(
                package,
                &format!("diff `{}` against `fixtures/{snapshot}`", actual.display()),
            ));
        }
    }
    Ok(())
}

/// Rewrite every public API snapshot and the fixture manifest from the live surface.
///
/// `rename` maps reference identities (package and snapshot names) to the generated
/// project's identities so this owner serves both the reference and a cloned foundation.
pub(crate) fn refresh(root: &Path, rename: impl Fn(&str) -> String) -> Result<(), Error> {
    for &(package, snapshot) in SNAPSHOTS {
        let package = rename(package);
        let snapshot = rename(snapshot);
        let output = invoke(root, &package)?;
        fs::write(root.join("fixtures").join(snapshot), output)
            .map_err(|err| failure(&package, &err.to_string()))?;
    }
    refresh_manifest(root)
}

/// Regenerate `fixtures/MANIFEST.sha256` with OS `sha256sum` over every other fixture.
fn refresh_manifest(root: &Path) -> Result<(), Error> {
    let fixtures = root.join("fixtures");
    let mut names = Vec::new();
    for entry in fs::read_dir(&fixtures).map_err(|err| failure("fixtures", &err.to_string()))? {
        let entry = entry.map_err(|err| failure("fixtures", &err.to_string()))?;
        let file_type = entry
            .file_type()
            .map_err(|err| failure("fixtures", &err.to_string()))?;
        if entry.file_name() == OsStr::new("MANIFEST.sha256") || !file_type.is_file() {
            continue;
        }
        let name = entry
            .file_name()
            .to_str()
            .map(str::to_owned)
            .ok_or_else(|| failure("fixtures", "non-UTF-8 fixture name"))?;
        names.push(name);
    }
    names.sort();
    let output = Command::new("sha256sum")
        .current_dir(&fixtures)
        .args(names.iter().map(String::as_str))
        .output()
        .map_err(|err| failure("fixtures", &format!("cannot run sha256sum: {err}")))?;
    if !output.status.success() {
        return Err(failure(
            "fixtures",
            &String::from_utf8_lossy(&output.stderr),
        ));
    }
    fs::write(fixtures.join("MANIFEST.sha256"), output.stdout)
        .map_err(|err| failure("fixtures", &err.to_string()))
}
