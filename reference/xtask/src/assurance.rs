//! Isolated compiler checks. The ordinary product build stays on pinned stable Rust.
//!
//! The domain owners maintain this pass because syntax cannot distinguish an
//! aliased operator from a local namesake. Keep the two probe cases together.

use std::path::Path;
use std::process::Command;

use crate::error::Error;

fn failure(detail: impl Into<String>) -> Error {
    Error::gate(
        "NUM-01",
        detail,
        "check the pinned Dylint setup and use named checked arithmetic",
    )
}

fn driver(root: &Path) -> Command {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .env("CARGO_NET_OFFLINE", "true")
        .env("DYLINT_LIBRARIES_DIR", root.join("target/dylint/libraries"))
        .args([
            "dylint",
            "--fail-on-no-libraries",
            "--path",
            "../assurance/domain_arithmetic",
        ]);
    command
}

/// Exercise both controls before accepting a clean run on the actual domain crates.
pub(super) fn run(root: &Path) -> Result<(), Error> {
    let version = Command::new("cargo")
        .args(["dylint", "--version"])
        .output()
        .map_err(|err| failure(err.to_string()))?;
    if !version.status.success()
        || String::from_utf8_lossy(&version.stdout).trim() != "cargo-dylint 6.6.0"
    {
        return Err(failure("expected cargo-dylint 6.6.0"));
    }
    let locked = Command::new("cargo")
        .current_dir(root)
        .args([
            "metadata",
            "--manifest-path",
            "../assurance/domain_arithmetic/Cargo.toml",
            "--format-version",
            "1",
            "--locked",
            "--offline",
        ])
        .stdout(std::process::Stdio::null())
        .status()
        .map_err(|err| failure(err.to_string()))?;
    if !locked.success() {
        return Err(failure("cannot resolve the pinned compiler lint offline"));
    }
    for violation in [false, true] {
        let mut command = driver(root);
        command.args([
            "--manifest-path",
            "../assurance/probe/Cargo.toml",
            "--",
            "--locked",
            "--offline",
        ]);
        if violation {
            command.args(["--features", "violation"]);
        }
        let output = command.output().map_err(|err| failure(err.to_string()))?;
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        if output.status.success() == violation
            || (violation && !diagnostic.contains("error: [NUM-01]"))
        {
            return Err(failure(format!(
                "Dylint control failed (violation={violation}): {diagnostic}"
            )));
        }
    }
    let status = driver(root)
        .args([
            "--no-deps",
            "-p",
            "demo-core",
            "-p",
            "demo-engine-*",
            "--",
            "--locked",
            "--offline",
        ])
        .status()
        .map_err(|err| failure(err.to_string()))?;
    if !status.success() {
        return Err(failure(format!("domain lint failed with {status}")));
    }
    Ok(())
}
