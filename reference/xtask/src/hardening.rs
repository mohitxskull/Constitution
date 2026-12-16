//! Nightly UB hardening lanes: `cargo-careful` and `AddressSanitizer` (`[VER-04]`, `[LINT-04]`).
//!
//! Miri interprets the abstract machine and is the primary UB oracle. `cargo-careful`
//! keeps the real LLVM backend but enables extra UB checks, and `AddressSanitizer`
//! instruments native memory accesses that Miri cannot model (FFI, allocator and
//! standard-library internals). The three are complementary; none replaces another.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::error::{Error, ErrorKind};

/// Hard wall-clock bound for the sanitizer build and run.
const SANITIZER_TIMEOUT: Duration = Duration::from_mins(30);

/// Packages exercised by both hardening steps.
const PACKAGES: [&str; 2] = ["demo-core", "demo-engine-control"];

/// `AddressSanitizer` target triple; `-Zbuild-std` needs an explicit target.
const SANITIZER_TARGET: &str = "x86_64-unknown-linux-gnu";

/// Trybuild snapshots pin stable-compiler diagnostics, which nightly renders differently
/// (extra `impl` context). The stable verify lane owns them, so hardening runs skip them.
const SKIPPED_TESTS: [&str; 2] = [
    "permit_unauthorized_usage_rejected",
    "clock_domains_reject_cross_domain_comparison",
];

/// Pure, assertable shape of the `AddressSanitizer` invocation.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SanitizerPlan {
    /// Arguments passed to `cargo` after the timeout wrapper.
    pub(crate) arguments: Vec<&'static str>,
    /// Environment variables required by the sanitizer build.
    pub(crate) environment: Vec<(&'static str, &'static str)>,
    /// Wall-clock bound in seconds.
    pub(crate) timeout_seconds: u64,
}

/// Build the `ASan` plan without touching the filesystem or process environment.
pub(crate) fn sanitizer_plan() -> SanitizerPlan {
    // Rustdoc's doctest binaries link without the sanitizer runtime, so ASan runs test targets.
    let mut arguments = vec![
        "+nightly",
        "test",
        "-Zbuild-std",
        "--target",
        SANITIZER_TARGET,
        "--locked",
        "--offline",
        "--tests",
    ];
    for package in PACKAGES {
        arguments.push("-p");
        arguments.push(package);
    }
    arguments.push("--");
    for test in SKIPPED_TESTS {
        arguments.push("--skip");
        arguments.push(test);
    }
    SanitizerPlan {
        arguments,
        environment: vec![
            ("RUSTFLAGS", "-Zsanitizer=address"),
            ("CARGO_NET_OFFLINE", "true"),
        ],
        timeout_seconds: SANITIZER_TIMEOUT.as_secs(),
    }
}

/// Run `cargo careful test` over the hardened packages on the nightly toolchain.
///
/// # Errors
///
/// Returns a `[LINT-04]` diagnostic when the careful run cannot start or fails.
pub(crate) fn run_careful(root: &Path) -> Result<(), Error> {
    let mut arguments = vec!["+nightly", "careful", "test", "--locked", "--offline"];
    for package in PACKAGES {
        arguments.push("-p");
        arguments.push(package);
    }
    arguments.push("--");
    for test in SKIPPED_TESTS {
        arguments.push("--skip");
        arguments.push(test);
    }
    crate::run_command(root, "cargo", &arguments)
}

/// Run `AddressSanitizer` over the hardened packages under a bounded timeout.
///
/// # Errors
///
/// Returns a `[LINT-04]` diagnostic when the sanitizer cannot start, times out, or
/// reports a memory error.
pub(crate) fn run_sanitizer(root: &Path) -> Result<(), Error> {
    let plan = sanitizer_plan();
    let status = Command::new("timeout")
        .current_dir(root)
        .arg(plan.timeout_seconds.to_string())
        .arg("cargo")
        .args(&plan.arguments)
        .envs(plan.environment.iter().copied())
        .status()
        .map_err(|err| {
            failure(
                format!("cannot run the AddressSanitizer lane: {err}"),
                "provision coreutils `timeout`, the nightly toolchain and rust-src",
            )
        })?;
    if status.success() {
        return Ok(());
    }
    let detail = if status.code() == Some(124) {
        format!(
            "AddressSanitizer lane exceeded its {}s timeout",
            plan.timeout_seconds
        )
    } else {
        format!("AddressSanitizer lane exited with {status}")
    };
    Err(failure(
        detail,
        "fix the reported memory error; never disable the sanitizer silently",
    ))
}

/// Three-part diagnostic for a hardening-lane failure.
fn failure(detail: impl Into<String>, remediation: impl Into<String>) -> Error {
    Error::new(ErrorKind::CommandFailed, "LINT-04", detail, remediation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizer_plan_pins_flags_environment_and_timeout() {
        let plan = sanitizer_plan();
        assert_eq!(
            plan.arguments,
            [
                "+nightly",
                "test",
                "-Zbuild-std",
                "--target",
                "x86_64-unknown-linux-gnu",
                "--locked",
                "--offline",
                "--tests",
                "-p",
                "demo-core",
                "-p",
                "demo-engine-control",
                "--",
                "--skip",
                "permit_unauthorized_usage_rejected",
                "--skip",
                "clock_domains_reject_cross_domain_comparison",
            ]
        );
        assert_eq!(
            plan.environment,
            [
                ("RUSTFLAGS", "-Zsanitizer=address"),
                ("CARGO_NET_OFFLINE", "true"),
            ]
        );
        assert_eq!(plan.timeout_seconds, 1800);
    }
}
